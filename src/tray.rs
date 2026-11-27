//! System tray icon, balloon notifications, and right-click context menu.

use crate::win_util::{to_wide_null, APP_NAME};
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, LoadIconW,
    PostMessageW, RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenuEx, HICON,
    IDI_APPLICATION, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 10;
pub const CMD_CAPTURE: u16 = 1001;
pub const CMD_OPEN_FOLDER: u16 = 1002;
pub const CMD_SETTINGS: u16 = 1003;
pub const CMD_STARTUP: u16 = 1004;
pub const CMD_VERSION: u16 = 1005;
pub const CMD_EXIT: u16 = 1006;

const TRAY_UID: u32 = 1;

pub struct TrayController {
    hwnd: HWND,
    hicon: HICON,
    owns_icon: bool,
    startup_checked: bool,
    added: bool,
    pub taskbar_created_msg: u32,
}

impl TrayController {
    pub fn new(hwnd: HWND, startup_checked: bool) -> Self {
        let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
        // Resource ID 1 is embedded from assets/app.ico via build.rs.
        let res_icon = unsafe { LoadIconW(hinst, 1usize as *const u16) };
        let (hicon, owns_icon) = if res_icon != std::ptr::null_mut() {
            (res_icon, true)
        } else {
            (unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) }, false)
        };
        let msg_name = to_wide_null("TaskbarCreated");
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(msg_name.as_ptr()) };

        Self {
            hwnd,
            hicon,
            owns_icon,
            startup_checked,
            added: false,
            taskbar_created_msg,
        }
    }

    pub fn hicon(&self) -> HICON {
        self.hicon
    }

    pub fn show(&mut self) {
        let mut nid = self.base_nid();
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        nid.hIcon = self.hicon;
        copy_wide_fixed(&mut nid.szTip, "xPrtSc  Alt+A");
        if unsafe { Shell_NotifyIconW(NIM_ADD, &nid) } != 0 {
            self.added = true;
        }
    }

    pub fn recreate_if_needed(&mut self) {
        self.added = false;
        self.show();
    }

    pub fn set_startup_checked(&mut self, checked: bool) {
        self.startup_checked = checked;
    }

    pub fn is_startup_checked(&self) -> bool {
        self.startup_checked
    }

    pub fn notify(&self, message: &str) {
        let trimmed = message.trim();
        if trimmed.is_empty() || !self.added {
            return;
        }
        let clipped: String = trimmed.chars().take(220).collect();
        let mut nid = self.base_nid();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        nid.Anonymous.uTimeout = 2500;
        copy_wide_fixed(&mut nid.szInfoTitle, APP_NAME);
        copy_wide_fixed(&mut nid.szInfo, &clipped);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    /// Displays the tray context menu and returns the selected command ID (or 0 if dismissed).
    /// Must NOT be called while holding a `RefCell` borrow on app state, because `TrackPopupMenuEx`
    /// pumps a nested Win32 message loop (`WM_TIMER`, etc.).
    pub fn show_context_menu(hwnd: HWND, startup_checked: bool) -> u16 {
        let hmenu = unsafe { CreatePopupMenu() };
        if hmenu == std::ptr::null_mut() {
            return 0;
        }

        append_str(hmenu, MF_STRING, CMD_CAPTURE, "开始截图");
        append_str(hmenu, MF_STRING, CMD_OPEN_FOLDER, "打开截图文件夹");
        append_str(hmenu, MF_STRING, CMD_SETTINGS, "设置");
        let startup_flags = MF_STRING
            | if startup_checked {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        append_str(hmenu, startup_flags, CMD_STARTUP, "开机自启");
        unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null()) };
        append_str(hmenu, MF_STRING | MF_GRAYED, CMD_VERSION, "版本 0.1.0");
        append_str(hmenu, MF_STRING, CMD_EXIT, "退出");

        let mut pt = POINT { x: 0, y: 0 };
        let cmd = unsafe {
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            let selected = TrackPopupMenuEx(
                hmenu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                hwnd,
                std::ptr::null(),
            );
            // Required per MSDN KB135788 so the task switcher / tray menu dismisses cleanly.
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(hmenu);
            selected
        };
        if cmd > 0 {
            cmd as u16
        } else {
            0
        }
    }

    fn base_nid(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_UID;
        nid
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        if self.added {
            let nid = self.base_nid();
            unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
            self.added = false;
        }
        if self.owns_icon && self.hicon != std::ptr::null_mut() {
            unsafe { DestroyIcon(self.hicon) };
            self.hicon = std::ptr::null_mut();
        }
    }
}

fn append_str(hmenu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU, flags: u32, id: u16, label: &str) {
    let w = to_wide_null(label);
    unsafe { AppendMenuW(hmenu, flags, id as usize, w.as_ptr()) };
}

fn copy_wide_fixed<const N: usize>(dst: &mut [u16; N], text: &str) {
    dst.fill(0);
    for (idx, code) in text.encode_utf16().take(N.saturating_sub(1)).enumerate() {
        dst[idx] = code;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, EndMenu, GetWindowLongPtrW, KillTimer,
        RegisterClassExW, SetTimer, SetWindowLongPtrW, GWLP_USERDATA, WNDCLASSEXW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    #[test]
    #[ignore = "opens a transient Win32 popup menu on the live desktop; run with --ignored"]
    fn popup_menu_allows_timer_reentrancy_without_refcell_panic() {
        struct TestState {
            ticks: u32,
        }

        unsafe extern "system" fn wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_TIMER {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<TestState>;
                if !ptr.is_null() {
                    let cell = &*ptr;
                    let mut st = cell.borrow_mut();
                    st.ticks += 1;
                    if st.ticks >= 5 {
                        EndMenu();
                    }
                }
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        let cls = to_wide_null("xPrtSc.MenuReentrancyTest");
        let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        unsafe { RegisterClassExW(&wc) };

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls.as_ptr(),
                cls.as_ptr(),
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
        assert_ne!(hwnd, std::ptr::null_mut());

        let state = Rc::new(RefCell::new(TestState { ticks: 0 }));
        let raw = Rc::into_raw(Rc::clone(&state));
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
            SetTimer(hwnd, 1, 40, None);
        }

        // Borrow is NOT held across `show_context_menu` -> WM_TIMER must fire >=5 times without panic.
        let cmd = TrayController::show_context_menu(hwnd, true);
        assert_eq!(cmd, 0);
        assert!(state.borrow().ticks >= 5);

        unsafe {
            KillTimer(hwnd, 1);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(raw));
            DestroyWindow(hwnd);
        }
    }
}
