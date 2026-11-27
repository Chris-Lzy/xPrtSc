//! Shared Windows utilities: UTF-16 strings, DPI queries, fonts, mutex, and foreground activation.

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{CreateFontW, GetDC, GetDeviceCaps, ReleaseDC, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, HFONT, LOGPIXELSY, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, CreateMutexW, GetCurrentThreadId, ReleaseMutex, WaitForSingleObject,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, MessageBoxW, SetForegroundWindow,
    ShowWindow, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, SW_SHOW,
};

pub const APP_NAME: &str = "xPrtSc";
pub const MUTEX_NAME: &str = r"Local\xPrtSc.Screenshot.SingleInstance";

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn wide_buf_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn window_dpi(hwnd: HWND) -> u32 {
    if hwnd != std::ptr::null_mut() {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi >= 72 {
            return dpi;
        }
    }
    let hdc = unsafe { GetDC(std::ptr::null_mut()) };
    if hdc != std::ptr::null_mut() {
        let dpi = unsafe { GetDeviceCaps(hdc, LOGPIXELSY as i32) };
        unsafe { ReleaseDC(std::ptr::null_mut(), hdc) };
        if dpi >= 72 {
            return dpi as u32;
        }
    }
    96
}

pub fn dpi_scale(hwnd: HWND) -> f32 {
    (window_dpi(hwnd) as f32 / 96.0).clamp(1.0, 3.0)
}

pub fn scale_px(px: i32, scale: f32) -> i32 {
    ((px as f32) * scale).round() as i32
}

pub fn create_ui_font(pt: i32, dpi: u32, bold: bool) -> HFONT {
    let height = -((pt * dpi as i32) / 72);
    let weight = if bold { 600 } else { 400 };
    let face = to_wide_null("Microsoft YaHei UI");
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_SWISS) as u32,
            face.as_ptr(),
        )
    }
}

pub fn show_info_box(owner: HWND, text: &str) {
    let msg = to_wide_null(text);
    let title = to_wide_null(APP_NAME);
    unsafe { MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

pub fn show_warning_box(owner: HWND, text: &str) {
    let msg = to_wide_null(text);
    let title = to_wide_null(APP_NAME);
    unsafe { MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING) };
}

pub fn show_error_box(owner: HWND, text: &str) {
    let msg = to_wide_null(text);
    let title = to_wide_null(APP_NAME);
    unsafe { MessageBoxW(owner, msg.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
}

/// Brings a popup or overlay window to the foreground even when triggered from a background hotkey.
pub fn activate_foreground(hwnd: HWND) {
    if hwnd == std::ptr::null_mut() {
        return;
    }
    unsafe { ShowWindow(hwnd, SW_SHOW) };
    let fg = unsafe { GetForegroundWindow() };
    let fg_thread = if fg != std::ptr::null_mut() {
        unsafe { GetWindowThreadProcessId(fg, std::ptr::null_mut()) }
    } else {
        0
    };
    let cur_thread = unsafe { GetCurrentThreadId() };
    let attached = if fg_thread != 0 && fg_thread != cur_thread {
        unsafe { AttachThreadInput(fg_thread, cur_thread, 1) != 0 }
    } else {
        false
    };

    unsafe {
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }

    if attached {
        unsafe { AttachThreadInput(fg_thread, cur_thread, 0) };
    }
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
    owned: bool,
}

impl SingleInstanceGuard {
    pub fn try_acquire() -> Option<Self> {
        let name = to_wide_null(MUTEX_NAME);
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle == std::ptr::null_mut() {
            return None;
        }
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already {
            // Try waiting 0ms in case the previous mutex was abandoned cleanly.
            let wait = unsafe { WaitForSingleObject(handle, 0) };
            // WAIT_OBJECT_0 == 0, WAIT_ABANDONED == 0x80
            if wait == 0 || wait == 0x0000_0080 {
                return Some(Self {
                    handle,
                    owned: true,
                });
            }
            unsafe { CloseHandle(handle) };
            return None;
        }

        let wait = unsafe { WaitForSingleObject(handle, 0) };
        let owned = wait == 0 || wait == 0x0000_0080;
        if !owned {
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self { handle, owned: true })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if self.handle != std::ptr::null_mut() {
            if self.owned {
                unsafe { ReleaseMutex(self.handle) };
            }
            unsafe { CloseHandle(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

#[inline]
pub fn loword(lparam: LPARAM) -> i32 {
    (lparam as isize & 0xFFFF) as i16 as i32
}

#[inline]
pub fn hiword(lparam: LPARAM) -> i32 {
    ((lparam as isize >> 16) & 0xFFFF) as i16 as i32
}

#[inline]
pub fn wparam_lo(wparam: WPARAM) -> u16 {
    (wparam & 0xFFFF) as u16
}
