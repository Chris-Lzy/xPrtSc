//! Native Win32 OCR result window (`xPrtSc - 文字识别`).

use crate::clipboard;
use crate::win_util::{
    create_ui_font, dpi_scale, scale_px, show_warning_box, to_wide_null, window_dpi, wparam_lo,
};
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, GetStockObject, HBRUSH, HFONT, WHITE_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, LoadCursorW, MoveWindow, RegisterClassExW, SendMessageW, SetWindowLongPtrW,
    SetWindowTextW, ShowWindow, TranslateMessage, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CS_HREDRAW,
    CS_VREDRAW, CW_USEDEFAULT, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GWLP_USERDATA, HICON,
    IDC_ARROW, IDCANCEL, IDOK, MSG, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_SETFONT, WM_SIZE, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOPMOST,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL,
};
use crate::ocr::OcrResult;

const ID_HEADLINE: i32 = 201;
const ID_BODY: i32 = 202;
const ID_COPY: i32 = 203;
const ID_CLOSE: i32 = 204;

struct OcrWindowState {
    clipboard_hwnd: HWND,
    closed: Arc<AtomicBool>,
    text: String,
    headline: String,
    body: String,
    can_copy: bool,
    hwnd_headline: HWND,
    hwnd_body: HWND,
    hwnd_copy: HWND,
    hwnd_close: HWND,
    font_title: HFONT,
    font_body: HFONT,
    bg_brush: HBRUSH,
}

impl Drop for OcrWindowState {
    fn drop(&mut self) {
        if self.font_title != std::ptr::null_mut() {
            unsafe { DeleteObject(self.font_title as _) };
        }
        if self.font_body != std::ptr::null_mut() {
            unsafe { DeleteObject(self.font_body as _) };
        }
        if self.bg_brush != std::ptr::null_mut() {
            unsafe { DeleteObject(self.bg_brush as _) };
        }
    }
}

pub fn show_ocr_result(
    owner_hwnd: HWND,
    clipboard_hwnd: HWND,
    hicon: HICON,
    result: &OcrResult,
) {
    let (headline, body, text, can_copy) = if result.success {
        let recognized = result.text.clone().unwrap_or_default();
        let head = if recognized.is_empty() {
            "服务已响应，没有识别到文字。".to_string()
        } else if !result.lines.is_empty() {
            format!("识别完成，共 {} 行。", result.lines.len())
        } else {
            "识别完成。".to_string()
        };
        let copy_ok = !recognized.is_empty();
        (head, recognized.clone(), recognized, copy_ok)
    } else {
        let err = result
            .error
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("OCR 服务没有返回可用内容。")
            .to_string();
        ("没有得到识别结果".to_string(), err, String::new(), false)
    };

    let class_name = to_wide_null("xPrtSc.OcrResultWindow");
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(ocr_wnd_proc),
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

    let closed = Arc::new(AtomicBool::new(false));
    let state = Box::new(OcrWindowState {
        clipboard_hwnd,
        closed: Arc::clone(&closed),
        text,
        headline,
        body,
        can_copy,
        hwnd_headline: std::ptr::null_mut(),
        hwnd_body: std::ptr::null_mut(),
        hwnd_copy: std::ptr::null_mut(),
        hwnd_close: std::ptr::null_mut(),
        font_title: std::ptr::null_mut(),
        font_body: std::ptr::null_mut(),
        bg_brush: unsafe { CreateSolidBrush(0x00F9_F7F6) },
    });
    let state_ptr = Box::into_raw(state);

    let dpi = window_dpi(owner_hwnd);
    let scale = (dpi as f32 / 96.0).clamp(1.0, 3.0);
    let win_w = scale_px(520, scale);
    let win_h = scale_px(380, scale);

    let title = to_wide_null("xPrtSc - 文字识别");
    let ex_style = if owner_hwnd != std::ptr::null_mut() {
        WS_EX_TOPMOST
    } else {
        0
    };
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            win_w,
            win_h,
            owner_hwnd,
            std::ptr::null_mut(),
            hinst,
            state_ptr as *const _,
        )
    };
    if hwnd == std::ptr::null_mut() {
        unsafe { drop(Box::from_raw(state_ptr)) };
        return;
    }

    if owner_hwnd != std::ptr::null_mut() {
        unsafe { EnableWindow(owner_hwnd, 0) };
    }

    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(hwnd);
    }

    let mut msg: MSG = unsafe { zeroed() };
    while !closed.load(Ordering::Acquire)
        && unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0
    {
        if msg.message == windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYDOWN
            && msg.wParam == 0x1B
        {
            unsafe { DestroyWindow(hwnd) };
            continue;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if owner_hwnd != std::ptr::null_mut() {
        unsafe {
            EnableWindow(owner_hwnd, 1);
            SetFocus(owner_hwnd);
        }
    }
}

unsafe extern "system" fn ocr_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        let cs = &*(lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        let state_ptr = cs.lpCreateParams as *mut OcrWindowState;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        let state = &mut *state_ptr;
        init_ocr_controls(hwnd, state);
        layout_ocr_controls(hwnd, state);
        return 0;
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OcrWindowState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match msg {
        WM_SIZE => {
            layout_ocr_controls(hwnd, state);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
            windows_sys::Win32::Graphics::Gdi::SetBkMode(hdc, 1);
            windows_sys::Win32::Graphics::Gdi::SetTextColor(hdc, 0x0027_1811);
            if state.bg_brush != std::ptr::null_mut() {
                state.bg_brush as isize
            } else {
                GetStockObject(WHITE_BRUSH as i32) as isize
            }
        }
        WM_COMMAND => {
            let id = wparam_lo(wparam) as i32;
            match id {
                ID_COPY => {
                    if !state.text.is_empty() {
                        match clipboard::copy_text(state.clipboard_hwnd, &state.text) {
                            Ok(()) => {
                                let msg = to_wide_null("文本已复制。");
                                SetWindowTextW(state.hwnd_headline, msg.as_ptr());
                            }
                            Err(e) => {
                                show_warning_box(hwnd, &format!("复制失败：{e}"));
                            }
                        }
                    }
                    0
                }
                ID_CLOSE | IDCANCEL | IDOK => {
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

unsafe fn init_ocr_controls(hwnd: HWND, state: &mut OcrWindowState) {
    let dpi = window_dpi(hwnd);
    state.font_title = create_ui_font(12, dpi, true);
    state.font_body = create_ui_font(10, dpi, false);

    let cls_static = to_wide_null("STATIC");
    let cls_edit = to_wide_null("EDIT");
    let cls_button = to_wide_null("BUTTON");

    let head_w = to_wide_null(&state.headline);
    state.hwnd_headline = CreateWindowExW(
        0,
        cls_static.as_ptr(),
        head_w.as_ptr(),
        WS_CHILD | WS_VISIBLE,
        0,
        0,
        10,
        10,
        hwnd,
        ID_HEADLINE as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_headline, WM_SETFONT, state.font_title as usize, 1);

    // Win32 EDIT expects CRLF for multiline rendering.
    let body_crlf = state.body.replace("\r\n", "\n").replace('\n', "\r\n");
    let body_w = to_wide_null(&body_crlf);
    state.hwnd_body = CreateWindowExW(
        0,
        cls_edit.as_ptr(),
        body_w.as_ptr(),
        WS_CHILD
            | WS_VISIBLE
            | WS_BORDER
            | WS_VSCROLL
            | WS_TABSTOP
            | ES_MULTILINE as u32
            | ES_READONLY as u32
            | ES_AUTOVSCROLL as u32,
        0,
        0,
        10,
        10,
        hwnd,
        ID_BODY as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_body, WM_SETFONT, state.font_body as usize, 1);

    let copy_w = to_wide_null("复制文本");
    state.hwnd_copy = CreateWindowExW(
        0,
        cls_button.as_ptr(),
        copy_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
        0,
        0,
        10,
        10,
        hwnd,
        ID_COPY as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_copy, WM_SETFONT, state.font_body as usize, 1);
    EnableWindow(state.hwnd_copy, if state.can_copy { 1 } else { 0 });

    let close_w = to_wide_null("关闭");
    state.hwnd_close = CreateWindowExW(
        0,
        cls_button.as_ptr(),
        close_w.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        0,
        0,
        10,
        10,
        hwnd,
        ID_CLOSE as usize as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    SendMessageW(state.hwnd_close, WM_SETFONT, state.font_body as usize, 1);
}

unsafe fn layout_ocr_controls(hwnd: HWND, state: &OcrWindowState) {
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let s = dpi_scale(hwnd);

    let pad = scale_px(18, s);
    let head_h = scale_px(26, s);
    let btn_w = scale_px(92, s);
    let btn_h = scale_px(32, s);
    let gap = scale_px(10, s);

    let inner_w = (w - pad * 2).max(100);
    let body_y = pad + head_h + gap;
    let body_h = (h - body_y - pad - btn_h - gap).max(60);
    let btn_y = body_y + body_h + gap;

    MoveWindow(state.hwnd_headline, pad, pad, inner_w, head_h, 1);
    MoveWindow(state.hwnd_body, pad, body_y, inner_w, body_h, 1);
    MoveWindow(
        state.hwnd_copy,
        w - pad - btn_w * 2 - gap,
        btn_y,
        btn_w,
        btn_h,
        1,
    );
    MoveWindow(state.hwnd_close, w - pad - btn_w, btn_y, btn_w, btn_h, 1);
}
