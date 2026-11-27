#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::rc::Rc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, IsWindow, KillTimer, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetTimer, SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, MSG, SW_SHOWNORMAL, WM_APP,
    WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use xprtsc::capture;
use xprtsc::gdiplus::GdiplusGuard;
use xprtsc::ocr::OcrClient;
use xprtsc::overlay::{self, OverlayCallbacks};
use xprtsc::quicksave::{default_pictures_dir, resolve_directory};
use xprtsc::settings::{load_from, save_to, AppSettings};
use xprtsc::settings_ui;
use xprtsc::startup;
use xprtsc::tray::{
    TrayController, CMD_CAPTURE, CMD_EXIT, CMD_OPEN_FOLDER, CMD_SETTINGS, CMD_STARTUP,
    WM_TRAY_CALLBACK,
};
use xprtsc::wechat_watch;
use xprtsc::win_util::{
    activate_foreground, show_error_box, show_info_box, show_warning_box, to_wide_null, wparam_lo,
    SingleInstanceGuard,
};

const HOTKEY_ID: i32 = 0x4A01;
const VK_A: u32 = 0x41;
const TIMER_WECHAT_ID: usize = 1;
const WM_APP_NOTIFY: u32 = WM_APP + 60;

struct AppState {
    hwnd: HWND,
    tray: TrayController,
    settings: AppSettings,
    ocr_client: OcrClient,
    hotkey_registered: bool,
    hotkey_failure_notified: bool,
    wechat_running: bool,
    active_overlay: HWND,
    settings_open: bool,
}

fn main() {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    }

    let _instance = match SingleInstanceGuard::try_acquire() {
        Some(g) => g,
        None => {
            show_info_box(
                std::ptr::null_mut(),
                "xPrtSc 已经在运行，请查看任务栏右下角的托盘图标。",
            );
            unsafe { CoUninitialize() };
            return;
        }
    };

    let _gdip = match GdiplusGuard::startup() {
        Ok(g) => g,
        Err(err) => {
            show_error_box(std::ptr::null_mut(), &format!("初始化图形引擎失败：{err}"));
            unsafe { CoUninitialize() };
            return;
        }
    };

    let mut settings = load_from(None);
    settings.run_at_startup = startup::is_enabled();
    let ocr_client = OcrClient::from_settings(&settings);

    let class_name = to_wide_null("xPrtSc.HostWindow");
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(host_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    unsafe { RegisterClassExW(&wc) };

    let title = to_wide_null("xPrtSc.Hotkey");
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            -20000,
            -20000,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };
    if hwnd == std::ptr::null_mut() {
        show_error_box(std::ptr::null_mut(), "无法创建后台消息窗口");
        unsafe { CoUninitialize() };
        return;
    }

    let mut tray = TrayController::new(hwnd, settings.run_at_startup);
    tray.show();

    let wechat_now = wechat_watch::is_wechat_running();
    let app = Rc::new(RefCell::new(AppState {
        hwnd,
        tray,
        settings,
        ocr_client,
        hotkey_registered: false,
        hotkey_failure_notified: false,
        wechat_running: wechat_now,
        active_overlay: std::ptr::null_mut(),
        settings_open: false,
    }));

    let app_holder = Box::into_raw(Box::new(Rc::clone(&app)));
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_holder as isize) };

    {
        let mut st = app.borrow_mut();
        apply_hotkey(&mut st, wechat_now, false);
        if wechat_now {
            st.tray
                .notify("xPrtSc 已在后台运行。检测到微信，Alt+A 已让出，可从托盘菜单开始截图。");
        } else {
            st.tray.notify("xPrtSc 已在后台运行。按 Alt+A 开始截图。");
        }
    }

    unsafe { SetTimer(hwnd, TIMER_WECHAT_ID, 1000, None) };

    let mut msg: MSG = unsafe { zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    unsafe {
        KillTimer(hwnd, TIMER_WECHAT_ID);
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Rc<RefCell<AppState>>;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
        CoUninitialize();
    }
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Rc<RefCell<AppState>>;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &*state_ptr;

    let taskbar_msg = app
        .try_borrow()
        .map(|s| s.tray.taskbar_created_msg)
        .unwrap_or(0);
    if taskbar_msg != 0 && msg == taskbar_msg {
        if let Ok(mut st) = app.try_borrow_mut() {
            st.tray.recreate_if_needed();
        }
        return 0;
    }

    match msg {
        WM_HOTKEY => {
            if wparam as i32 == HOTKEY_ID {
                on_hotkey_pressed(app);
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_WECHAT_ID {
                let running = wechat_watch::is_wechat_running();
                if let Ok(mut st) = app.try_borrow_mut() {
                    if running != st.wechat_running {
                        st.wechat_running = running;
                        apply_hotkey(&mut st, running, true);
                    }
                }
            }
            0
        }
        WM_TRAY_CALLBACK => {
            let ev = (lparam as u32) & 0xFFFF;
            if ev == WM_LBUTTONDBLCLK {
                start_capture(app);
            } else if ev == WM_RBUTTONUP {
                let (menu_hwnd, startup_checked) = {
                    let st = app.borrow();
                    (st.hwnd, st.tray.is_startup_checked())
                };
                // Borrow is dropped BEFORE TrackPopupMenuEx pumps nested messages.
                let cmd = TrayController::show_context_menu(menu_hwnd, startup_checked);
                if cmd == CMD_CAPTURE {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
                if cmd != 0 {
                    handle_command(app, cmd);
                }
            }
            0
        }
        WM_APP_NOTIFY => {
            let ptr = lparam as *mut String;
            if !ptr.is_null() {
                let text = Box::from_raw(ptr);
                if let Ok(st) = app.try_borrow() {
                    st.tray.notify(&text);
                }
            }
            0
        }
        WM_COMMAND => {
            let cmd = wparam_lo(wparam);
            handle_command(app, cmd);
            0
        }
        WM_DESTROY => {
            if let Ok(mut st) = app.try_borrow_mut() {
                unregister_hotkey(&mut st);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn handle_command(app: &Rc<RefCell<AppState>>, cmd: u16) {
    match cmd {
        CMD_CAPTURE => start_capture(app),
        CMD_OPEN_FOLDER => open_save_folder(app),
        CMD_SETTINGS => show_settings_dialog(app),
        CMD_STARTUP => toggle_startup(app),
        CMD_EXIT => {
            let (host_hwnd, overlay_hwnd) = {
                let st = app.borrow();
                (st.hwnd, st.active_overlay)
            };
            if overlay_hwnd != std::ptr::null_mut() && unsafe { IsWindow(overlay_hwnd) != 0 } {
                unsafe { DestroyWindow(overlay_hwnd) };
            }
            {
                let mut st = app.borrow_mut();
                unregister_hotkey(&mut st);
            }
            unsafe {
                DestroyWindow(host_hwnd);
                PostQuitMessage(0);
            }
        }
        _ => {}
    }
}

fn apply_hotkey(st: &mut AppState, wechat_running: bool, notify: bool) {
    if wechat_running {
        unregister_hotkey(st);
        st.hotkey_failure_notified = false;
        if notify {
            st.tray
                .notify("检测到微信正在运行，已让出 Alt+A。可从托盘菜单开始截图。");
        }
        return;
    }

    if register_hotkey(st) {
        st.hotkey_failure_notified = false;
        if notify {
            st.tray.notify("微信已退出，Alt+A 已恢复。");
        }
        return;
    }

    if !st.hotkey_failure_notified {
        st.hotkey_failure_notified = true;
        st.tray
            .notify("无法注册 Alt+A，快捷键可能被其他程序占用。可从托盘菜单开始截图。");
    }
}

fn register_hotkey(st: &mut AppState) -> bool {
    if st.hotkey_registered {
        return true;
    }
    let ok = unsafe { RegisterHotKey(st.hwnd, HOTKEY_ID, MOD_ALT | MOD_NOREPEAT, VK_A) != 0 };
    st.hotkey_registered = ok;
    ok
}

fn unregister_hotkey(st: &mut AppState) {
    if st.hotkey_registered {
        unsafe { UnregisterHotKey(st.hwnd, HOTKEY_ID) };
        st.hotkey_registered = false;
    }
}

fn on_hotkey_pressed(app: &Rc<RefCell<AppState>>) {
    if wechat_watch::is_wechat_running() {
        let mut st = app.borrow_mut();
        unregister_hotkey(&mut st);
        st.wechat_running = true;
        st.hotkey_failure_notified = false;
        st.tray
            .notify("检测到微信正在运行，已忽略这次 Alt+A。");
        return;
    }
    start_capture(app);
}

fn start_capture(app: &Rc<RefCell<AppState>>) {
    {
        let st = app.borrow();
        if st.active_overlay != std::ptr::null_mut() && unsafe { IsWindow(st.active_overlay) != 0 } {
            activate_foreground(st.active_overlay);
            return;
        }
    }

    let frame = match capture::capture_virtual_screen() {
        Ok(f) => f,
        Err(err) => {
            app.borrow().tray.notify(&format!("截图失败：{err}"));
            return;
        }
    };

    let st = app.borrow();
    let host_hwnd_val = st.hwnd as usize;
    let hicon = st.tray.hicon();
    let settings = st.settings.clone();
    let ocr_client = st.ocr_client.clone();
    let app_weak = Rc::downgrade(app);
    drop(st);

    let callbacks = OverlayCallbacks {
        clipboard_hwnd: host_hwnd_val as HWND,
        hicon,
        settings,
        ocr_client,
        notify: Box::new(move |msg: &str| {
            let boxed = Box::into_raw(Box::new(msg.to_string()));
            let posted = unsafe {
                PostMessageW(host_hwnd_val as HWND, WM_APP_NOTIFY, 0, boxed as isize)
            };
            if posted == 0 {
                unsafe { drop(Box::from_raw(boxed)) };
            }
        }),
        on_closed: Box::new(move |closed_hwnd: HWND| {
            if let Some(rc) = app_weak.upgrade() {
                if let Ok(mut st) = rc.try_borrow_mut() {
                    if st.active_overlay == closed_hwnd {
                        st.active_overlay = std::ptr::null_mut();
                    }
                }
            }
        }),
    };

    match overlay::open_overlay(frame, callbacks) {
        Ok(overlay_hwnd) => {
            app.borrow_mut().active_overlay = overlay_hwnd;
        }
        Err(err) => {
            app.borrow().tray.notify(&format!("截图失败：{err}"));
        }
    }
}

fn show_settings_dialog(app: &Rc<RefCell<AppState>>) {
    {
        let mut st = app.borrow_mut();
        if st.settings_open {
            return;
        }
        st.settings_open = true;
    }

    let (current_settings, hicon, host_hwnd) = {
        let st = app.borrow();
        (st.settings.clone(), st.tray.hicon(), st.hwnd)
    };
    let wechat_now = wechat_watch::is_wechat_running();
    let updated_opt = settings_ui::show_settings(&current_settings, wechat_now, hicon);

    let mut st = app.borrow_mut();
    st.settings_open = false;

    let Some(mut updated) = updated_opt else {
        return;
    };

    if updated.run_at_startup != startup::is_enabled() {
        if let Err(err) = startup::set_enabled(updated.run_at_startup) {
            show_warning_box(host_hwnd, &format!("开机自启没有写入成功：{err}"));
            updated.run_at_startup = startup::is_enabled();
        }
    }

    if let Err(err) = save_to(&updated, None) {
        show_warning_box(host_hwnd, &format!("设置没有保存：{err}"));
        return;
    }

    st.ocr_client = OcrClient::from_settings(&updated);
    st.settings = updated;
    st.tray.set_startup_checked(startup::is_enabled());
    st.tray.notify("设置已保存。");
}

fn toggle_startup(app: &Rc<RefCell<AppState>>) {
    let target = !startup::is_enabled();
    if let Err(err) = startup::set_enabled(target) {
        let mut st = app.borrow_mut();
        st.tray.set_startup_checked(startup::is_enabled());
        st.tray.notify(&format!("开机自启设置失败：{err}"));
        return;
    }

    let mut st = app.borrow_mut();
    st.settings.run_at_startup = target;
    let _ = save_to(&st.settings, None);
    st.tray.set_startup_checked(target);
}

fn open_save_folder(app: &Rc<RefCell<AppState>>) {
    let quick_save_dir = {
        let st = app.borrow();
        st.settings.quick_save_directory.clone()
    };
    let folder = resolve_directory(Some(&quick_save_dir), &default_pictures_dir());
    if let Err(err) = std::fs::create_dir_all(&folder) {
        if let Ok(st) = app.try_borrow() {
            st.tray.notify(&format!("无法创建保存目录：{err}"));
        }
        return;
    }
    let op = to_wide_null("open");
    let path_w = to_wide_null(&folder.to_string_lossy());
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        if let Ok(st) = app.try_borrow() {
            st.tray.notify("无法打开截图文件夹");
        }
    }
}
