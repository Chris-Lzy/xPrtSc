//! Multi-monitor virtual desktop capture via GDI BitBlt into a 32bpp top-down BGRA buffer.

use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetDC, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC, HMONITOR, MONITORINFO, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

#[derive(Debug, Clone, Copy)]
pub struct MonitorBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone)]
pub struct CapturedFrame {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: i32,
    pub height: i32,
    #[allow(dead_code)]
    pub monitor_count: usize,
    /// Top-down BGRA bytes (`width * height * 4`), alpha forced to 255.
    pub bgra: Vec<u8>,
}

pub fn query_monitors() -> Vec<MonitorBounds> {
    let mut list: Vec<MonitorBounds> = Vec::new();
    unsafe extern "system" fn enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let out = &mut *(data as *mut Vec<MonitorBounds>);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmonitor, &mut info) != 0 {
            let rc = info.rcMonitor;
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            if w > 0 && h > 0 {
                out.push(MonitorBounds {
                    x: rc.left,
                    y: rc.top,
                    width: w,
                    height: h,
                });
            }
        }
        1
    }

    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(enum_proc),
            (&mut list as *mut Vec<MonitorBounds>) as LPARAM,
        );
    }

    if list.is_empty() {
        let x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let w = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        if w > 0 && h > 0 {
            list.push(MonitorBounds {
                x,
                y,
                width: w,
                height: h,
            });
        }
    }

    list
}

pub fn capture_virtual_screen() -> Result<CapturedFrame, String> {
    let monitors = query_monitors();
    if monitors.is_empty() {
        return Err("没有检测到显示器".to_string());
    }

    let mut left = i32::MAX;
    let mut top = i32::MAX;
    let mut right = i32::MIN;
    let mut bottom = i32::MIN;
    for m in &monitors {
        left = left.min(m.x);
        top = top.min(m.y);
        right = right.max(m.x + m.width);
        bottom = bottom.max(m.y + m.height);
    }

    let width = right - left;
    let height = bottom - top;
    if width <= 0 || height <= 0 || width > 32000 || height > 32000 {
        return Err("屏幕尺寸无效".to_string());
    }

    let bgra = capture_dib_bitblt(left, top, width, height, &monitors)?;
    Ok(CapturedFrame {
        origin_x: left,
        origin_y: top,
        width,
        height,
        monitor_count: monitors.len(),
        bgra,
    })
}

fn capture_dib_bitblt(
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    monitors: &[MonitorBounds],
) -> Result<Vec<u8>, String> {
    let screen_dc = unsafe { GetDC(std::ptr::null_mut()) };
    if screen_dc == std::ptr::null_mut() {
        return Err("无法获取屏幕设备上下文".to_string());
    }

    struct DcGuard(HDC, bool);
    impl Drop for DcGuard {
        fn drop(&mut self) {
            if self.0 != std::ptr::null_mut() {
                if self.1 {
                    unsafe { ReleaseDC(std::ptr::null_mut(), self.0) };
                } else {
                    unsafe { DeleteDC(self.0) };
                }
            }
        }
    }

    let _screen_guard = DcGuard(screen_dc, true);
    let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
    if mem_dc == std::ptr::null_mut() {
        return Err("无法创建内存设备上下文".to_string());
    }
    let _mem_guard = DcGuard(mem_dc, false);

    let mut bmi: BITMAPINFO = unsafe { zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height, // Top-down DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbitmap: HBITMAP = unsafe {
        CreateDIBSection(
            screen_dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            std::ptr::null_mut(),
            0,
        )
    };
    if hbitmap == std::ptr::null_mut() || bits_ptr.is_null() {
        return Err("无法分配截图位图缓冲区".to_string());
    }

    struct BitmapGuard(HBITMAP);
    impl Drop for BitmapGuard {
        fn drop(&mut self) {
            if self.0 != std::ptr::null_mut() {
                unsafe { DeleteObject(self.0 as _) };
            }
        }
    }
    let _bmp_guard = BitmapGuard(hbitmap);

    let prev = unsafe { SelectObject(mem_dc, hbitmap as _) };
    let mut copied = unsafe { BitBlt(mem_dc, 0, 0, width, height, screen_dc, left, top, SRCCOPY) != 0 };

    if !copied {
        // Fallback: BitBlt each monitor individually into the virtual canvas.
        let mut any_ok = false;
        for m in monitors {
            let ok = unsafe {
                BitBlt(
                    mem_dc,
                    m.x - left,
                    m.y - top,
                    m.width,
                    m.height,
                    screen_dc,
                    m.x,
                    m.y,
                    SRCCOPY,
                ) != 0
            };
            any_ok |= ok;
        }
        copied = any_ok;
    }

    unsafe { SelectObject(mem_dc, prev) };
    if !copied {
        return Err("BitBlt 屏幕抓取失败".to_string());
    }

    let byte_len = (width as usize) * (height as usize) * 4;
    let src = unsafe { std::slice::from_raw_parts(bits_ptr as *const u8, byte_len) };
    let mut out = src.to_vec();
    // Force opaque alpha because GDI BitBlt leaves the padding byte as 0 on many drivers.
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    Ok(out)
}
