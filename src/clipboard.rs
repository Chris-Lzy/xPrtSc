//! Robust Win32 clipboard writer fixing `CLIPBRD_E_CANT_OPEN` ("无法写入剪贴板，可能被其他程序占用").
//!
//! Improvements over WPF `Clipboard.SetDataObject`:
//! 1. Pre-encodes CF_DIB and PNG bytes before touching the clipboard lock.
//! 2. Uses direct Win32 `OpenClipboard(persistent_hwnd)` with a real persistent window owner
//!    instead of COM/OLE delayed rendering or an ephemeral overlay window.
//! 3. Retries across ~1.25s with progressive backoff so transient locks from Windows Clipboard
//!    History (`svchost`), RDP (`rdpclip.exe`), browsers, or chat apps never fail spuriously.

use crate::export::{self, ComposedImage};
use crate::win_util::{to_wide_null, wide_buf_to_string};
use std::path::Path;
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetOpenClipboardWindow, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

const CF_UNICODETEXT_FMT: u32 = 13;
const CF_DIB_FMT: u32 = 8;

struct ClipboardSession;

impl Drop for ClipboardSession {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

fn open_clipboard_with_retry(owner_hwnd: HWND) -> Result<ClipboardSession, String> {
    // 10 * 10ms + 15 * 25ms + 15 * 50ms = 1225ms total tolerance.
    const MAX_ATTEMPTS: usize = 40;
    let mut last_err = 0u32;

    for attempt in 0..MAX_ATTEMPTS {
        if unsafe { OpenClipboard(owner_hwnd) } != 0 {
            return Ok(ClipboardSession);
        }
        last_err = unsafe { GetLastError() };

        // If our own persistent window somehow still held the clipboard open, release and retry immediately.
        if owner_hwnd != std::ptr::null_mut() && unsafe { GetOpenClipboardWindow() } == owner_hwnd {
            unsafe { CloseClipboard() };
            continue;
        }

        let delay_ms = if attempt < 10 {
            10
        } else if attempt < 25 {
            25
        } else {
            50
        };
        thread::sleep(Duration::from_millis(delay_ms));
    }

    // Final fallback without explicit owner if HWND was rejected.
    if owner_hwnd != std::ptr::null_mut() && unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
        return Ok(ClipboardSession);
    }

    let blocker = describe_clipboard_holder();
    match blocker {
        Some(proc_name) => Err(format!(
            "无法写入剪贴板，可能被其他程序占用（占用进程：{proc_name}，错误码：{last_err}）"
        )),
        None => Err(format!(
            "无法写入剪贴板，可能被其他程序占用（错误码：{last_err}）"
        )),
    }
}

fn describe_clipboard_holder() -> Option<String> {
    let holder = unsafe { GetOpenClipboardWindow() };
    if holder == std::ptr::null_mut() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(holder, &mut pid) };
    if pid == 0 {
        return None;
    }
    let proc_handle: HANDLE = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_handle == std::ptr::null_mut() {
        return Some(format!("PID {pid}"));
    }
    let mut buf = vec![0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(proc_handle, 0, buf.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(proc_handle) };
    if ok == 0 || len == 0 {
        return Some(format!("PID {pid}"));
    }
    let full = wide_buf_to_string(&buf[..len as usize]);
    let name = Path::new(&full)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&full)
        .to_string();
    Some(name)
}

fn alloc_hglobal(bytes: &[u8]) -> Result<HGLOBAL, String> {
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
    if hmem == std::ptr::null_mut() {
        return Err("剪贴板内存分配失败".to_string());
    }
    let ptr = unsafe { GlobalLock(hmem) } as *mut u8;
    if ptr.is_null() {
        unsafe { GlobalFree(hmem) };
        return Err("锁定剪贴板内存失败".to_string());
    }
    // SAFETY: `ptr` points to `bytes.len()` writable bytes from GlobalAlloc.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        GlobalUnlock(hmem);
    }
    Ok(hmem)
}

fn set_clipboard_bytes(format: u32, bytes: &[u8]) -> Result<(), String> {
    let hmem = alloc_hglobal(bytes)?;
    let handle = unsafe { SetClipboardData(format, hmem as HANDLE) };
    if handle == std::ptr::null_mut() {
        let err = unsafe { GetLastError() };
        unsafe { GlobalFree(hmem) };
        return Err(format!("写入剪贴板数据失败（错误码：{err}）"));
    }
    // Once SetClipboardData succeeds, the system owns `hmem`.
    Ok(())
}

pub fn copy_image(owner_hwnd: HWND, image: &ComposedImage) -> Result<(), String> {
    let dib = export::build_cf_dib(image);
    let png = export::encode_png(image)?;
    let png_name = to_wide_null("PNG");
    let cf_png = unsafe { RegisterClipboardFormatW(png_name.as_ptr()) };

    let _guard = open_clipboard_with_retry(owner_hwnd)?;
    if unsafe { EmptyClipboard() } == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("清空剪贴板失败（错误码：{err}）"));
    }

    set_clipboard_bytes(CF_DIB_FMT, &dib)?;
    if cf_png != 0 {
        let _ = set_clipboard_bytes(cf_png, &png);
    }
    Ok(())
}

pub fn copy_text(owner_hwnd: HWND, text: &str) -> Result<(), String> {
    let wide = to_wide_null(text);
    let byte_slice =
        unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };

    let _guard = open_clipboard_with_retry(owner_hwnd)?;
    if unsafe { EmptyClipboard() } == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("清空剪贴板失败（错误码：{err}）"));
    }
    set_clipboard_bytes(CF_UNICODETEXT_FMT, byte_slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "mutates the live Windows clipboard; run explicitly with --ignored"]
    fn live_windows_clipboard_accepts_cf_dib_and_png() {
        let img = ComposedImage {
            width: 4,
            height: 4,
            bgra: vec![0x33, 0xAA, 0x55, 0xFF].repeat(16),
        };
        copy_image(std::ptr::null_mut(), &img).expect("copy_image must succeed");
    }
}
