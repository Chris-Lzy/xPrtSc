//! Native Win32 settings window (`xPrtSc - 设置`).

use crate::win_util::{
    create_ui_font, dpi_scale, scale_px, to_wide_null, wide_buf_to_string, window_dpi, wparam_lo,
};
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    TBM_SETPOS, TBM_SETRANGE, TBM_SETTICFREQ, TBS_AUTOTICKS, TRACKBAR_CLASSW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::Shell::{
    SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW,
    LoadCursorW, PostMessageW, RegisterClassExW, SendMessageW, SetWindowLongPtrW, SetWindowTextW,
    ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, GWLP_USERDATA, HICON, IDC_ARROW,
    IDCANCEL, IDOK, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY, WM_HSCROLL, WM_SETFONT, WM_USER, WNDCLASSEXW,
    WS_BORDER, WS_CAPTION, WS_CHILD, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
const TBM_GETPOS: u32 = WM_USER;
use crate::ocr::{normalize_base_url, OcrClient, NOT_DEPLOYED_MESSAGE};
use crate::settings::AppSettings;

const ID_FOLDER_EDIT: i32 = 301;
const ID_BROWSE_BTN: i32 = 302;
const ID_QUALITY_SLIDER: i32 = 303;
const ID_QUALITY_VAL: i32 = 304;
const ID_OCR_URL: i32 = 305;
const ID_OCR_ERR: i32 = 306;
const ID_TIMEOUT_EDIT: i32 = 307;
const ID_TEST_OCR: i32 = 308;
const ID_TEST_RESULT: i32 = 309;
const ID_STARTUP_CHK: i32 = 310;
const ID_SAVE_BTN: i32 = 311;
const ID_CANCEL_BTN: i32 = 312;
const ID_STATUS_DOT: i32 = 313;

const WM_APP_OCR_TEST_DONE: u32 = WM_APP + 40;

struct SettingsState {
    draft: AppSettings,
    wechat_running: bool,
    saved: bool,
    alive: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    hwnd_folder: HWND,
    hwnd_slider: HWND,
    hwnd_quality_val: HWND,
    hwnd_ocr_url: HWND,
    hwnd_ocr_err: HWND,
    hwnd_timeout: HWND,
    hwnd_test_btn: HWND,
    hwnd_test_res: HWND,
    hwnd_startup: HWND,
    font_title: HFONT,
    font_bold: HFONT,
    font_normal: HFONT,
    bg_brush: HBRUSH,
}

impl Drop for SettingsState {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        for f in [self.font_title, self.font_bold, self.font_normal] {
            if f != std::ptr::null_mut() {
                unsafe { DeleteObject(f as _) };
            }
        }
        if self.bg_brush != std::ptr::null_mut() {
            unsafe { DeleteObject(self.bg_brush as _) };
        }
    }
}

pub fn show_settings(
    settings: &AppSettings,
    wechat_running: bool,
    hicon: HICON,
) -> Option<AppSettings> {
    let class_name = to_wide_null("xPrtSc.SettingsWindow");
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: hicon,
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: unsafe { CreateSolidBrush(0x00F9_F7F6) },
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: hicon,
    };
    unsafe { RegisterClassExW(&wc) };

    let mut result_slot: Option<AppSettings> = None;
    let closed = Arc::new(AtomicBool::new(false));
    let state = Box::new(SettingsState {
        draft: settings.clone(),
        wechat_running,
        saved: false,
        alive: Arc::new(AtomicBool::new(true)),
        closed: Arc::clone(&closed),
        hwnd_folder: std::ptr::null_mut(),
        hwnd_slider: std::ptr::null_mut(),
        hwnd_quality_val: std::ptr::null_mut(),
        hwnd_ocr_url: std::ptr::null_mut(),
        hwnd_ocr_err: std::ptr::null_mut(),
        hwnd_timeout: std::ptr::null_mut(),
        hwnd_test_btn: std::ptr::null_mut(),
        hwnd_test_res: std::ptr::null_mut(),
        hwnd_startup: std::ptr::null_mut(),
        font_title: std::ptr::null_mut(),
        font_bold: std::ptr::null_mut(),
        font_normal: std::ptr::null_mut(),
        bg_brush: unsafe { CreateSolidBrush(0x00F9_F7F6) },
    });
    let state_ptr = Box::into_raw(state);

    let scale = dpi_scale(std::ptr::null_mut());
    let win_w = scale_px(540, scale);
    let win_h = scale_px(585, scale);
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = ((screen_w - win_w) / 2).max(0);
    let y = ((screen_h - win_h) / 2).max(0);

    let title = to_wide_null("xPrtSc - 设置");
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::WS_OVERLAPPED
                | WS_CAPTION
                | WS_SYSMENU,
            x,
            y,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            state_ptr as *const _,
        )
    };
    if hwnd == std::ptr::null_mut() {
        unsafe { drop(Box::from_raw(state_ptr)) };
        return None;
    }

    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(hwnd);
    }

    let mut msg: MSG = unsafe { zeroed() };
    while !closed.load(Ordering::Acquire)
        && unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0
    {
        if unsafe { IsDialogMessageW(hwnd, &msg) } != 0 {
            continue;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let _ = &mut result_slot;
    LAST_SAVED_SETTINGS.lock().ok().and_then(|mut g| g.take())
}

static LAST_SAVED_SETTINGS: std::sync::Mutex<Option<AppSettings>> = std::sync::Mutex::new(None);

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        let cs = &*(lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        let state_ptr = cs.lpCreateParams as *mut SettingsState;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        let state = &mut *state_ptr;
        if let Ok(mut g) = LAST_SAVED_SETTINGS.lock() {
            *g = None;
        }
        build_settings_controls(hwnd, state);
        return 0;
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match msg {
        WM_HSCROLL => {
            if lparam as HWND == state.hwnd_slider {
                let pos = SendMessageW(state.hwnd_slider, TBM_GETPOS, 0, 0) as i32;
                let snapped = ((pos + 2) / 5 * 5).clamp(50, 100);
                let txt = to_wide_null(&snapped.to_string());
                SetWindowTextW(state.hwnd_quality_val, txt.as_ptr());
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctrl = lparam as HWND;
            SetBkMode(hdc, 1);
            let id = windows_sys::Win32::UI::WindowsAndMessaging::GetDlgCtrlID(ctrl);
            if id == ID_OCR_ERR {
                SetTextColor(hdc, 0x001C_1CB9);
            } else if id == ID_STATUS_DOT {
                SetTextColor(
                    hdc,
                    if state.wechat_running {
                        0x0006_77D9
                    } else {
                        0x006A_B312
                    },
                );
            } else {
                SetTextColor(hdc, 0x0027_1811);
            }
            state.bg_brush as isize
        }
        WM_APP_OCR_TEST_DONE => {
            let msg_ptr = lparam as *mut String;
            if !msg_ptr.is_null() {
                let text = Box::from_raw(msg_ptr);
                let w = to_wide_null(&text);
                SetWindowTextW(state.hwnd_test_res, w.as_ptr());
            }
            EnableWindow(state.hwnd_test_btn, 1);
            0
        }
        WM_COMMAND => {
            let id = wparam_lo(wparam) as i32;
            match id {
                ID_BROWSE_BTN => {
                    if let Some(chosen) = browse_folder(hwnd, "选择快速保存目录") {
                        let w = to_wide_null(&chosen);
                        SetWindowTextW(state.hwnd_folder, w.as_ptr());
                    }
                    0
                }
                ID_TEST_OCR => {
                    run_ocr_test(hwnd, state);
                    0
                }
                ID_SAVE_BTN | IDOK => {
                    if save_from_controls(state) {
                        if let Ok(mut g) = LAST_SAVED_SETTINGS.lock() {
                            *g = Some(state.draft.clone());
                        }
                        DestroyWindow(hwnd);
                    }
                    0
                }
                ID_CANCEL_BTN | IDCANCEL => {
                    DestroyWindow(hwnd);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            state.closed.store(true, Ordering::Release);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(state_ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn build_settings_controls(hwnd: HWND, state: &mut SettingsState) {
    let dpi = window_dpi(hwnd);
    let s = dpi_scale(hwnd);
    state.font_title = create_ui_font(16, dpi, true);
    state.font_bold = create_ui_font(10, dpi, true);
    state.font_normal = create_ui_font(10, dpi, false);

    let cls_static = to_wide_null("STATIC");
    let cls_edit = to_wide_null("EDIT");
    let cls_button = to_wide_null("BUTTON");
    let cls_track = TRACKBAR_CLASSW;

    let pad = scale_px(22, s);
    let mut rc: RECT = zeroed();
    windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
    let cw = rc.right - rc.left - pad * 2;
    let mut y = scale_px(18, s);

    let add_label = |text: &str, x: i32, y: i32, w: i32, h: i32, font: HFONT, id: i32| -> HWND {
        let wt = to_wide_null(text);
        let ctrl = CreateWindowExW(
            0,
            cls_static.as_ptr(),
            wt.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            x,
            y,
            w,
            h,
            hwnd,
            id as usize as _,
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        SendMessageW(ctrl, WM_SETFONT, font as usize, 1);
        ctrl
    };

    add_label("xPrtSc", pad, y, cw, scale_px(30, s), state.font_title, 0);
    y += scale_px(34, s);

    add_label(
        "Alt+A 开始截图。微信正在运行时，这个快捷键会自动让出。",
        pad,
        y,
        cw,
        scale_px(22, s),
        state.font_normal,
        0,
    );
    y += scale_px(28, s);

    add_label(
        "●",
        pad,
        y,
        scale_px(16, s),
        scale_px(22, s),
        state.font_bold,
        ID_STATUS_DOT,
    );
    let status_msg = if state.wechat_running {
        "微信正在运行，Alt+A 已让出。托盘菜单里的“开始截图”仍然可用。"
    } else {
        "微信未运行。按 Alt+A 开始截图。"
    };
    add_label(
        status_msg,
        pad + scale_px(18, s),
        y,
        cw - scale_px(18, s),
        scale_px(36, s),
        state.font_normal,
        0,
    );
    y += scale_px(42, s);

    add_label("快速保存目录", pad, y, cw, scale_px(20, s), state.font_bold, 0);
    y += scale_px(22, s);
    add_label(
        "留空则使用“图片\\xPrtSc”。快存文件名形如 xPrtSc_yyyyMMdd_HHmmss.png。",
        pad,
        y,
        cw,
        scale_px(20, s),
        state.font_normal,
        0,
    );
    y += scale_px(24, s);

    let browse_w = scale_px(76, s);
    let edit_h = scale_px(28, s);
    let folder_w = to_wide_null(&state.draft.quick_save_directory);
    state.hwnd_folder = CreateWindowExW(
        0,
        cls_edit.as_ptr(),
        folder_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        pad,
        y,
        cw - browse_w - scale_px(8, s),
        edit_h,
        hwnd,
        ID_FOLDER_EDIT as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_folder, WM_SETFONT, state.font_normal as usize, 1);

    let browse_txt = to_wide_null("浏览…");
    let browse_btn = CreateWindowExW(
        0,
        cls_button.as_ptr(),
        browse_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
        pad + cw - browse_w,
        y,
        browse_w,
        edit_h,
        hwnd,
        ID_BROWSE_BTN as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(browse_btn, WM_SETFONT, state.font_normal as usize, 1);
    y += scale_px(40, s);

    add_label("JPEG 质量", pad, y, cw, scale_px(20, s), state.font_bold, 0);
    y += scale_px(24, s);

    let val_w = scale_px(40, s);
    state.hwnd_slider = CreateWindowExW(
        0,
        cls_track,
        std::ptr::null(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | TBS_AUTOTICKS,
        pad,
        y,
        cw - val_w - scale_px(8, s),
        scale_px(32, s),
        hwnd,
        ID_QUALITY_SLIDER as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    let range_lparam = ((100isize & 0xFFFF) << 16) | (50isize & 0xFFFF);
    SendMessageW(state.hwnd_slider, TBM_SETRANGE, 1, range_lparam);
    SendMessageW(state.hwnd_slider, TBM_SETTICFREQ, 5, 0);
    SendMessageW(
        state.hwnd_slider,
        TBM_SETPOS,
        1,
        state.draft.jpeg_quality.clamp(50, 100) as isize,
    );
    state.hwnd_quality_val = add_label(
        &state.draft.jpeg_quality.clamp(50, 100).to_string(),
        pad + cw - val_w,
        y + scale_px(4, s),
        val_w,
        scale_px(22, s),
        state.font_normal,
        ID_QUALITY_VAL,
    );
    y += scale_px(40, s);

    add_label("OCR 服务地址", pad, y, cw, scale_px(20, s), state.font_bold, 0);
    y += scale_px(22, s);
    add_label(
        "留给本地服务 xiaomi-OCR-0（如 http://127.0.0.1:18765）。留空表示未部署。",
        pad,
        y,
        cw,
        scale_px(20, s),
        state.font_normal,
        0,
    );
    y += scale_px(24, s);

    let ocr_w = to_wide_null(&state.draft.ocr_base_url);
    state.hwnd_ocr_url = CreateWindowExW(
        0,
        cls_edit.as_ptr(),
        ocr_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        pad,
        y,
        cw,
        edit_h,
        hwnd,
        ID_OCR_URL as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_ocr_url, WM_SETFONT, state.font_normal as usize, 1);
    y += scale_px(30, s);

    state.hwnd_ocr_err = add_label("", pad, y, cw, scale_px(20, s), state.font_normal, ID_OCR_ERR);
    y += scale_px(22, s);

    add_label(
        "超时（秒）",
        pad,
        y + scale_px(4, s),
        scale_px(90, s),
        scale_px(22, s),
        state.font_bold,
        0,
    );
    let t_w = to_wide_null(&state.draft.ocr_timeout_seconds.to_string());
    state.hwnd_timeout = CreateWindowExW(
        0,
        cls_edit.as_ptr(),
        t_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP,
        pad + scale_px(96, s),
        y,
        scale_px(78, s),
        edit_h,
        hwnd,
        ID_TIMEOUT_EDIT as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_timeout, WM_SETFONT, state.font_normal as usize, 1);

    let test_txt = to_wide_null("测试 OCR 连接");
    state.hwnd_test_btn = CreateWindowExW(
        0,
        cls_button.as_ptr(),
        test_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
        pad + scale_px(190, s),
        y,
        scale_px(120, s),
        edit_h,
        hwnd,
        ID_TEST_OCR as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_test_btn, WM_SETFONT, state.font_normal as usize, 1);
    y += scale_px(34, s);

    state.hwnd_test_res =
        add_label("", pad, y, cw, scale_px(24, s), state.font_normal, ID_TEST_RESULT);
    y += scale_px(30, s);

    let startup_txt = to_wide_null("登录 Windows 后自动运行（管理员权限计划任务）");
    state.hwnd_startup = CreateWindowExW(
        0,
        cls_button.as_ptr(),
        startup_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        pad,
        y,
        cw,
        scale_px(24, s),
        hwnd,
        ID_STARTUP_CHK as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_startup, WM_SETFONT, state.font_normal as usize, 1);
    SendMessageW(
        state.hwnd_startup,
        BM_SETCHECK,
        if state.draft.run_at_startup { 1 } else { 0 },
        0,
    );
    y += scale_px(38, s);

    let btn_w = scale_px(88, s);
    let btn_h = scale_px(32, s);
    let gap = scale_px(10, s);

    let cancel_txt = to_wide_null("取消");
    let cancel_btn = CreateWindowExW(
        0,
        cls_button.as_ptr(),
        cancel_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
        pad + cw - btn_w * 2 - gap,
        y,
        btn_w,
        btn_h,
        hwnd,
        ID_CANCEL_BTN as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(cancel_btn, WM_SETFONT, state.font_normal as usize, 1);

    let save_txt = to_wide_null("保存");
    let save_btn = CreateWindowExW(
        0,
        cls_button.as_ptr(),
        save_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        pad + cw - btn_w,
        y,
        btn_w,
        btn_h,
        hwnd,
        ID_SAVE_BTN as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(save_btn, WM_SETFONT, state.font_normal as usize, 1);
}

unsafe fn read_window_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    wide_buf_to_string(&buf[..copied.max(0) as usize])
}

unsafe fn read_ocr_inputs(state: &SettingsState) -> Result<(String, i32), String> {
    let url_raw = read_window_text(state.hwnd_ocr_url);
    let normalized = match normalize_base_url(Some(&url_raw)) {
        Ok(Some(ep)) => ep.base_url,
        Ok(None) => String::new(),
        Err(e) => return Err(e),
    };

    let timeout_raw = read_window_text(state.hwnd_timeout);
    let timeout: i32 = timeout_raw
        .trim()
        .parse()
        .map_err(|_| "超时需要是 1 到 120 之间的整数".to_string())?;
    if !(1..=120).contains(&timeout) {
        return Err("超时需要是 1 到 120 之间的整数".to_string());
    }
    Ok((normalized, timeout))
}

unsafe fn run_ocr_test(hwnd: HWND, state: &SettingsState) {
    let empty = to_wide_null("");
    SetWindowTextW(state.hwnd_ocr_err, empty.as_ptr());

    let (url, timeout) = match read_ocr_inputs(state) {
        Ok(v) => v,
        Err(err) => {
            let ew = to_wide_null(&err);
            SetWindowTextW(state.hwnd_ocr_err, ew.as_ptr());
            SetWindowTextW(state.hwnd_test_res, ew.as_ptr());
            return;
        }
    };

    if url.is_empty() {
        let msg = to_wide_null(NOT_DEPLOYED_MESSAGE);
        SetWindowTextW(state.hwnd_test_res, msg.as_ptr());
        return;
    }

    EnableWindow(state.hwnd_test_btn, 0);
    let connecting = to_wide_null("正在连接…");
    SetWindowTextW(state.hwnd_test_res, connecting.as_ptr());

    let mut cfg = AppSettings::default();
    cfg.ocr_base_url = url;
    cfg.ocr_timeout_seconds = timeout;
    let client = OcrClient::from_settings(&cfg);
    let alive = Arc::clone(&state.alive);
    let hwnd_val = hwnd as usize;

    thread::spawn(move || {
        let health = client.check_health();
        let text = if health.available {
            format!(
                "已连上 {}。",
                health.service_name.as_deref().unwrap_or("xiaomi-OCR-0")
            )
        } else {
            health.message
        };
        if alive.load(Ordering::SeqCst) {
            let boxed = Box::into_raw(Box::new(text));
            let posted = PostMessageW(hwnd_val as HWND, WM_APP_OCR_TEST_DONE, 0, boxed as isize);
            if posted == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    });
}

unsafe fn save_from_controls(state: &mut SettingsState) -> bool {
    let empty = to_wide_null("");
    SetWindowTextW(state.hwnd_ocr_err, empty.as_ptr());

    let (url, timeout) = match read_ocr_inputs(state) {
        Ok(v) => v,
        Err(err) => {
            let ew = to_wide_null(&err);
            SetWindowTextW(state.hwnd_ocr_err, ew.as_ptr());
            return false;
        }
    };

    let folder = read_window_text(state.hwnd_folder);
    let pos = SendMessageW(state.hwnd_slider, TBM_GETPOS, 0, 0) as i32;
    let quality = ((pos + 2) / 5 * 5).clamp(50, 100);
    let startup = SendMessageW(state.hwnd_startup, BM_GETCHECK, 0, 0) == 1;

    state.draft.quick_save_directory = folder.trim().to_string();
    state.draft.ocr_base_url = url;
    state.draft.ocr_timeout_seconds = timeout;
    state.draft.jpeg_quality = quality;
    state.draft.run_at_startup = startup;
    state.draft.normalize();
    state.saved = true;
    true
}

unsafe fn browse_folder(owner: HWND, prompt: &str) -> Option<String> {
    let title_w = to_wide_null(prompt);
    let mut bi: BROWSEINFOW = zeroed();
    bi.hwndOwner = owner;
    bi.lpszTitle = title_w.as_ptr();
    bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    let pidl = SHBrowseForFolderW(&mut bi);
    if pidl.is_null() {
        return None;
    }
    let mut path_buf = [0u16; 1024];
    let ok = SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr());
    CoTaskMemFree(pidl as *const _);
    if ok != 0 {
        let s = wide_buf_to_string(&path_buf);
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}
