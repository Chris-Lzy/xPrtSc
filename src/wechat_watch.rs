//! Live WeChat process and window detection.

use crate::win_util::wide_buf_to_string;
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW};
use crate::wechat::{is_wechat_process_name, is_wechat_window_class};

pub fn is_wechat_running() -> bool {
    has_wechat_process() || has_wechat_window()
}

fn has_wechat_process() -> bool {
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap == std::ptr::null_mut() {
        return false;
    }

    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;

    let mut found = false;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let name = wide_buf_to_string(&entry.szExeFile);
            if is_wechat_process_name(Some(&name)) {
                found = true;
                break;
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }

    unsafe { CloseHandle(snap) };
    found
}

fn has_wechat_window() -> bool {
    let mut found = false;
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let flag = &mut *(lparam as *mut bool);
        let mut buf = [0u16; 256];
        let len = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            let cls = wide_buf_to_string(&buf[..len as usize]);
            if is_wechat_window_class(Some(&cls)) {
                *flag = true;
                return 0;
            }
        }
        1
    }

    unsafe {
        EnumWindows(Some(enum_proc), (&mut found as *mut bool) as LPARAM);
    }
    found
}
