//! Full-screen borderless capture, selection, annotation, and floating toolbar overlay.

use crate::capture::CapturedFrame;
use crate::clipboard;
use crate::export;
use crate::gdiplus::{Graphics, ScanBitmap};
use crate::ocr_ui;
use crate::painter;
use crate::win_util::{
    activate_foreground, create_ui_font, dpi_scale, hiword, loword, show_warning_box, to_wide_null,
    wide_buf_to_string, window_dpi,
};
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, GetDC, InvalidateRect, ReleaseDC, SelectObject, SetBkColor,
    SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HBRUSH, HDC,
    HFONT, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, LoadCursorW, PostMessageW, RegisterClassExW, SendMessageW, SetCursor,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL,
    GWLP_USERDATA, HICON, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM,
    IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_SHOW, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_CTLCOLOREDIT, WM_DESTROY,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_RBUTTONDOWN, WM_SETCURSOR, WM_SETFONT, WNDCLASSEXW, WS_BORDER, WS_CHILD, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use crate::annotation::{
    font_size_for_thickness, mosaic_block_size, thickness_name, AnnotationHistory, AnnotationItem,
    AnnotationTool, RectF, RgbColor, PALETTE, THICKNESS_OPTIONS,
};
use crate::geometry::{PixelRect, PointD, ResizeHandle};
use crate::ocr::{OcrClient, OcrResult, NOT_DEPLOYED_MESSAGE};
use crate::quicksave::{create_file_name, default_pictures_dir, resolve_directory, LocalStamp};
use crate::settings::AppSettings;

const WM_APP_COMMIT_TEXT: u32 = WM_APP + 50;
const WM_APP_CANCEL_TEXT: u32 = WM_APP + 51;
const WM_APP_TEXT_SHORTCUT: u32 = WM_APP + 52;
const WM_APP_OCR_DONE: u32 = WM_APP + 53;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    NewSelection,
    Move,
    Resize,
    Draw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePopup {
    None,
    Color,
    Width,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolbarAction {
    Tool(AnnotationTool),
    ColorPicker,
    WidthPicker,
    Undo,
    Redo,
    Clear,
    Copy,
    Save,
    QuickSave,
    Ocr,
    Confirm,
    Cancel,
}

#[derive(Debug, Clone, Copy)]
struct FRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl FRect {
    fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone)]
struct HitButton {
    rect: FRect,
    action: ToolbarAction,
    tooltip: String,
    enabled: bool,
}

#[derive(Clone)]
enum PopupChoice {
    Color(usize),
    Thickness(usize),
}

#[derive(Clone)]
struct HitPopupItem {
    rect: FRect,
    choice: PopupChoice,
    tooltip: &'static str,
}

struct BackBuffer {
    hdc: HDC,
    hbmp: HBITMAP,
    bits: *mut u8,
    byte_len: usize,
}

impl BackBuffer {
    fn new(width: i32, height: i32) -> Result<Self, String> {
        let screen_dc = unsafe { GetDC(std::ptr::null_mut()) };
        if screen_dc == std::ptr::null_mut() {
            return Err("无法获取屏幕 DC".to_string());
        }
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        let mut bmi: BITMAPINFO = unsafe { zeroed() };
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbmp = unsafe {
            CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut ptr,
                std::ptr::null_mut(),
                0,
            )
        };
        unsafe { ReleaseDC(std::ptr::null_mut(), screen_dc) };
        if mem_dc == std::ptr::null_mut() || hbmp == std::ptr::null_mut() || ptr.is_null() {
            if hbmp != std::ptr::null_mut() {
                unsafe { DeleteObject(hbmp as _) };
            }
            if mem_dc != std::ptr::null_mut() {
                unsafe { DeleteDC(mem_dc) };
            }
            return Err("无法创建覆盖层双缓冲".to_string());
        }
        unsafe { SelectObject(mem_dc, hbmp as _) };
        Ok(Self {
            hdc: mem_dc,
            hbmp,
            bits: ptr as *mut u8,
            byte_len: (width as usize) * (height as usize) * 4,
        })
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        if self.hbmp != std::ptr::null_mut() {
            unsafe { DeleteObject(self.hbmp as _) };
        }
        if self.hdc != std::ptr::null_mut() {
            unsafe { DeleteDC(self.hdc) };
        }
    }
}

pub struct OverlayCallbacks {
    pub clipboard_hwnd: HWND,
    pub hicon: HICON,
    pub settings: AppSettings,
    pub ocr_client: OcrClient,
    pub notify: Box<dyn Fn(&str)>,
    pub on_closed: Box<dyn Fn(HWND)>,
}

struct OverlayState {
    hwnd: HWND,
    frame: CapturedFrame,
    scene_bgra: Vec<u8>,
    back: BackBuffer,
    cb: OverlayCallbacks,
    alive: Arc<AtomicBool>,

    tool: AnnotationTool,
    color: RgbColor,
    thickness: f64,
    selection: Option<PixelRect>,
    selection_snapshot: PixelRect,
    selection_before_new: Option<PixelRect>,
    drag: DragMode,
    resize_handle: ResizeHandle,
    drag_start: PointD,
    history: AnnotationHistory,
    draft: Option<AnnotationItem>,

    popup: ActivePopup,
    toolbar_rect: Option<FRect>,
    popup_rect: Option<FRect>,
    toolbar_buttons: Vec<HitButton>,
    popup_items: Vec<HitPopupItem>,
    hover_action: Option<ToolbarAction>,
    hover_popup: Option<usize>,
    hover_tooltip: Option<(String, FRect)>,
    ocr_busy: bool,

    text_edit: HWND,
    text_origin: PointD,
    text_font: HFONT,
    text_bg_brush: HBRUSH,
}

impl Drop for OverlayState {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        if self.text_font != std::ptr::null_mut() {
            unsafe { DeleteObject(self.text_font as _) };
        }
        if self.text_bg_brush != std::ptr::null_mut() {
            unsafe { DeleteObject(self.text_bg_brush as _) };
        }
    }
}

pub fn open_overlay(frame: CapturedFrame, callbacks: OverlayCallbacks) -> Result<HWND, String> {
    let class_name = to_wide_null("xPrtSc.CaptureOverlay");
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(overlay_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: callbacks.hicon,
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_CROSS) },
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: callbacks.hicon,
    };
    unsafe { RegisterClassExW(&wc) };

    let back = BackBuffer::new(frame.width, frame.height)?;
    let scene_bgra = frame.bgra.clone();
    let ox = frame.origin_x;
    let oy = frame.origin_y;
    let w = frame.width;
    let h = frame.height;

    let state = Box::new(OverlayState {
        hwnd: std::ptr::null_mut(),
        frame,
        scene_bgra,
        back,
        cb: callbacks,
        alive: Arc::new(AtomicBool::new(true)),
        tool: AnnotationTool::Select,
        color: PALETTE[0].0,
        thickness: 4.0,
        selection: None,
        selection_snapshot: PixelRect::default(),
        selection_before_new: None,
        drag: DragMode::None,
        resize_handle: ResizeHandle::None,
        drag_start: PointD::new(0.0, 0.0),
        history: AnnotationHistory::default(),
        draft: None,
        popup: ActivePopup::None,
        toolbar_rect: None,
        popup_rect: None,
        toolbar_buttons: Vec::new(),
        popup_items: Vec::new(),
        hover_action: None,
        hover_popup: None,
        hover_tooltip: None,
        ocr_busy: false,
        text_edit: std::ptr::null_mut(),
        text_origin: PointD::new(0.0, 0.0),
        text_font: std::ptr::null_mut(),
        text_bg_brush: unsafe { CreateSolidBrush(0x00FF_FFFF) },
    });
    let state_ptr = Box::into_raw(state);

    let title = to_wide_null("xPrtSc");
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            ox,
            oy,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            state_ptr as *const _,
        )
    };

    if hwnd == std::ptr::null_mut() {
        unsafe { drop(Box::from_raw(state_ptr)) };
        return Err("无法创建截图覆盖层窗口".to_string());
    }

    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, ox, oy, w, h, SWP_NOACTIVATE);
        ShowWindow(hwnd, SW_SHOW);
        activate_foreground(hwnd);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }

    Ok(hwnd)
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_CREATE {
        let cs = &*(lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        let state_ptr = cs.lpCreateParams as *mut OverlayState;
        (*state_ptr).hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        return 0;
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match msg {
        WM_PAINT => {
            paint_overlay(state);
            0
        }
        windows_sys::Win32::UI::WindowsAndMessaging::WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            if loword(lparam) == 1 {
                1
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_LBUTTONDOWN => {
            let x = loword(lparam) as f64;
            let y = hiword(lparam) as f64;
            on_left_down(state, x, y);
            0
        }
        WM_LBUTTONDBLCLK => {
            let x = loword(lparam) as f64;
            let y = hiword(lparam) as f64;
            on_double_click(state, x, y);
            0
        }
        WM_MOUSEMOVE => {
            let x = loword(lparam) as f64;
            let y = hiword(lparam) as f64;
            on_mouse_move(state, x, y);
            0
        }
        WM_LBUTTONUP => {
            if state.drag != DragMode::None {
                end_drag(state, true);
            }
            0
        }
        WM_RBUTTONDOWN => {
            if state.text_edit != std::ptr::null_mut() {
                cancel_text_editor(state);
            } else if state.drag != DragMode::None {
                end_drag(state, false);
            } else {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_CAPTURECHANGED => {
            if state.drag != DragMode::None && lparam as HWND != hwnd {
                end_drag(state, true);
            }
            0
        }
        WM_KEYDOWN => {
            on_key_down(state, wparam as u32);
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            SetBkColor(hdc, 0x00FF_FFFF);
            let txt_col = if state.color.is_light() && state.color == RgbColor::new(255, 255, 255) {
                RgbColor::new(0x11, 0x18, 0x27).colorref()
            } else {
                state.color.colorref()
            };
            SetTextColor(hdc, txt_col);
            state.text_bg_brush as isize
        }
        WM_APP_COMMIT_TEXT => {
            commit_text_editor(state);
            0
        }
        WM_APP_CANCEL_TEXT => {
            cancel_text_editor(state);
            0
        }
        WM_APP_TEXT_SHORTCUT => {
            commit_text_editor(state);
            on_key_down(state, wparam as u32);
            0
        }
        WM_APP_OCR_DONE => {
            state.ocr_busy = false;
            let res_ptr = lparam as *mut OcrResult;
            if !res_ptr.is_null() {
                let res = Box::from_raw(res_ptr);
                set_topmost(state.hwnd, false);
                ocr_ui::show_ocr_result(state.hwnd, state.cb.clipboard_hwnd, state.cb.hicon, &res);
                set_topmost(state.hwnd, true);
                activate_foreground(state.hwnd);
            }
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            remove_text_editor(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(state_ptr);
            (boxed.cb.on_closed)(hwnd);
            drop(boxed);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn set_topmost(hwnd: HWND, topmost: bool) {
    SetWindowPos(
        hwnd,
        if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST },
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
}

fn is_key_down(vk: u16) -> bool {
    (unsafe { GetKeyState(vk as i32) } & (0x8000u16 as i16)) != 0
}

unsafe fn on_key_down(state: &mut OverlayState, vk: u32) {
    let ctrl = is_key_down(VK_CONTROL);
    let shift = is_key_down(VK_SHIFT);

    if vk == 0x1B {
        // Esc
        if state.text_edit != std::ptr::null_mut() {
            cancel_text_editor(state);
        } else if state.popup != ActivePopup::None {
            state.popup = ActivePopup::None;
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        } else if state.drag != DragMode::None {
            end_drag(state, false);
        } else {
            DestroyWindow(state.hwnd);
        }
        return;
    }

    if vk == 0x0D {
        // Enter
        if state.text_edit != std::ptr::null_mut() {
            commit_text_editor(state);
        } else {
            copy_to_clipboard(state, true);
        }
        return;
    }

    if ctrl && vk == b'Z' as u32 && !shift {
        undo(state);
    } else if (ctrl && vk == b'Y' as u32) || (ctrl && shift && vk == b'Z' as u32) {
        redo(state);
    } else if ctrl && vk == b'C' as u32 {
        copy_to_clipboard(state, false);
    } else if ctrl && vk == b'S' as u32 {
        save_as(state);
    }
}

unsafe fn on_double_click(state: &mut OverlayState, x: f64, y: f64) {
    if hit_toolbar_or_popup(state, x as f32, y as f32) {
        on_left_down(state, x, y);
        return;
    }
    if state.tool == AnnotationTool::Select {
        if let Some(sel) = state.selection {
            if sel.is_large_enough(4) && sel.contains(x, y) {
                copy_to_clipboard(state, true);
            }
        }
    }
}

unsafe fn on_left_down(state: &mut OverlayState, x: f64, y: f64) {
    let fx = x as f32;
    let fy = y as f32;

    if let Some(popup_rect) = state.popup_rect {
        if popup_rect.contains(fx, fy) {
            for item in state.popup_items.clone() {
                if item.rect.contains(fx, fy) {
                    match item.choice {
                        PopupChoice::Color(idx) => {
                            state.color = PALETTE[idx].0;
                        }
                        PopupChoice::Thickness(idx) => {
                            state.thickness = THICKNESS_OPTIONS[idx].0;
                        }
                    }
                    state.popup = ActivePopup::None;
                    InvalidateRect(state.hwnd, std::ptr::null(), 0);
                    return;
                }
            }
            return;
        }
    }

    if let Some(tb_rect) = state.toolbar_rect {
        if tb_rect.contains(fx, fy) {
            for btn in state.toolbar_buttons.clone() {
                if btn.rect.contains(fx, fy) {
                    if btn.enabled {
                        execute_toolbar_action(state, btn.action);
                    }
                    return;
                }
            }
            return;
        }
    }

    if state.popup != ActivePopup::None {
        state.popup = ActivePopup::None;
        InvalidateRect(state.hwnd, std::ptr::null(), 0);
    }

    SetFocus(state.hwnd);
    if state.text_edit != std::ptr::null_mut() {
        commit_text_editor(state);
    }

    let pixel = clamp_pixel(state, x, y);
    if let Some(current) = state.selection {
        if current.is_large_enough(4) {
            let handle = hit_test_handle(state, fx, fy);
            if handle != ResizeHandle::None {
                state.resize_handle = handle;
                begin_drag(state, DragMode::Resize, pixel, current);
                return;
            }
            if current.contains(pixel.x, pixel.y) {
                if state.tool == AnnotationTool::Select {
                    begin_drag(state, DragMode::Move, pixel, current);
                    return;
                }
                if state.tool == AnnotationTool::Text {
                    begin_text_edit(state, pixel);
                    return;
                }
                begin_drag(state, DragMode::Draw, pixel, current);
                state.draft = Some(create_draft(state, pixel));
                InvalidateRect(state.hwnd, std::ptr::null(), 0);
                return;
            }
        }
    }

    if state.tool != AnnotationTool::Select {
        if let Some(sel) = state.selection {
            if sel.is_large_enough(4) {
                return;
            }
        }
    }

    state.selection_before_new = state.selection;
    begin_drag(
        state,
        DragMode::NewSelection,
        pixel,
        state.selection.unwrap_or_default(),
    );
    state.selection = Some(PixelRect::normalize(
        pixel.x,
        pixel.y,
        pixel.x,
        pixel.y,
        state.frame.width,
        state.frame.height,
    ));
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
}

unsafe fn on_mouse_move(state: &mut OverlayState, x: f64, y: f64) {
    let pixel = clamp_pixel(state, x, y);
    if state.drag == DragMode::None {
        update_hover_and_cursor(state, x as f32, y as f32, pixel);
        return;
    }

    let shift = is_key_down(VK_SHIFT);
    match state.drag {
        DragMode::NewSelection => {
            let end = if shift {
                let (sx, sy) = PixelRect::constrain_square(
                    state.drag_start.x,
                    state.drag_start.y,
                    pixel.x,
                    pixel.y,
                );
                PointD::new(sx, sy)
            } else {
                pixel
            };
            state.selection = Some(PixelRect::normalize(
                state.drag_start.x,
                state.drag_start.y,
                end.x,
                end.y,
                state.frame.width,
                state.frame.height,
            ));
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        }
        DragMode::Move => {
            let dx = (pixel.x - state.drag_start.x).round() as i32;
            let dy = (pixel.y - state.drag_start.y).round() as i32;
            state.selection = Some(state.selection_snapshot.move_by(
                dx,
                dy,
                state.frame.width,
                state.frame.height,
            ));
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        }
        DragMode::Resize => {
            let dx = (pixel.x - state.drag_start.x).round() as i32;
            let dy = (pixel.y - state.drag_start.y).round() as i32;
            state.selection = Some(state.selection_snapshot.resize(
                state.resize_handle,
                dx,
                dy,
                state.frame.width,
                state.frame.height,
                8,
            ));
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        }
        DragMode::Draw => {
            update_draft(state, pixel, shift);
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        }
        DragMode::None => {}
    }
}

unsafe fn begin_drag(
    state: &mut OverlayState,
    mode: DragMode,
    pixel: PointD,
    snapshot: PixelRect,
) {
    state.drag = mode;
    state.drag_start = pixel;
    state.selection_snapshot = snapshot;
    SetCapture(state.hwnd);
}

unsafe fn end_drag(state: &mut OverlayState, commit: bool) {
    if state.drag == DragMode::None {
        return;
    }
    let mode = state.drag;
    state.drag = DragMode::None;
    if GetCapture() == state.hwnd {
        ReleaseCapture();
    }

    match mode {
        DragMode::NewSelection => {
            let valid = commit && state.selection.map(|s| s.is_large_enough(4)).unwrap_or(false);
            if !valid {
                state.selection = state.selection_before_new;
            } else {
                state.history.reset();
                state.draft = None;
                rebuild_scene_bgra(state);
            }
        }
        DragMode::Move | DragMode::Resize => {
            if !commit {
                state.selection = Some(state.selection_snapshot);
            }
        }
        DragMode::Draw => {
            if commit {
                if let Some(draft) = state.draft.take() {
                    if draft.is_worth_keeping() {
                        state.history.add(draft);
                        rebuild_scene_bgra(state);
                    }
                }
            } else {
                state.draft = None;
            }
        }
        DragMode::None => {}
    }
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
}

fn clamp_pixel(state: &OverlayState, x: f64, y: f64) -> PointD {
    PointD::new(
        x.clamp(0.0, f64::from(state.frame.width)),
        y.clamp(0.0, f64::from(state.frame.height)),
    )
}

fn create_draft(state: &OverlayState, start: PointD) -> AnnotationItem {
    let bounds = RectF {
        x: start.x,
        y: start.y,
        width: 0.0,
        height: 0.0,
    };
    match state.tool {
        AnnotationTool::Ellipse => AnnotationItem::Ellipse {
            color: state.color,
            thickness: state.thickness,
            bounds,
        },
        AnnotationTool::Arrow => AnnotationItem::Arrow {
            color: state.color,
            thickness: state.thickness,
            start,
            end: start,
        },
        AnnotationTool::Pen => AnnotationItem::Pen {
            color: state.color,
            thickness: state.thickness,
            points: vec![start],
        },
        AnnotationTool::Mosaic => AnnotationItem::Mosaic {
            bounds,
            block_size: mosaic_block_size(state.thickness),
        },
        _ => AnnotationItem::Rectangle {
            color: state.color,
            thickness: state.thickness,
            bounds,
        },
    }
}

fn update_draft(state: &mut OverlayState, current: PointD, shift: bool) {
    let start = state.drag_start;
    let thickness = state.thickness;
    let Some(draft) = state.draft.as_mut() else {
        return;
    };

    let end = match draft {
        AnnotationItem::Arrow { .. } if shift => PixelRect::snap_angle(start, current),
        AnnotationItem::Pen { .. } => current,
        _ if shift => {
            let (sx, sy) = PixelRect::constrain_square(start.x, start.y, current.x, current.y);
            PointD::new(sx, sy)
        }
        _ => current,
    };

    match draft {
        AnnotationItem::Rectangle { bounds, .. } | AnnotationItem::Ellipse { bounds, .. } => {
            *bounds = RectF::from_points(start, end);
        }
        AnnotationItem::Mosaic {
            bounds, block_size, ..
        } => {
            *bounds = RectF::from_points(start, end);
            *block_size = mosaic_block_size(thickness);
        }
        AnnotationItem::Arrow { end: arrow_end, .. } => {
            *arrow_end = end;
        }
        AnnotationItem::Pen { points, .. } => {
            if let Some(last) = points.last() {
                if (last.x - current.x).abs() + (last.y - current.y).abs() >= 1.5 {
                    points.push(current);
                }
            }
        }
        AnnotationItem::Text { .. } => {}
    }
}

fn rebuild_scene_bgra(state: &mut OverlayState) {
    state.scene_bgra.copy_from_slice(&state.frame.bgra);
    if !state.history.has_items() {
        return;
    }
    if let Some(bmp) = unsafe {
        ScanBitmap::from_bgra_mut(state.frame.width, state.frame.height, &mut state.scene_bgra)
    } {
        if let Some(gfx) = Graphics::from_bitmap(&bmp) {
            painter::paint_all(&gfx, &state.frame, state.history.items(), 0.0, 0.0);
        }
    }
}

unsafe fn execute_toolbar_action(state: &mut OverlayState, action: ToolbarAction) {
    match action {
        ToolbarAction::Tool(tool) => {
            commit_text_editor(state);
            state.popup = ActivePopup::None;
            state.tool = if state.tool == tool && tool != AnnotationTool::Select {
                AnnotationTool::Select
            } else {
                tool
            };
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        }
        ToolbarAction::ColorPicker => {
            state.popup = if state.popup == ActivePopup::Color {
                ActivePopup::None
            } else {
                ActivePopup::Color
            };
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        }
        ToolbarAction::WidthPicker => {
            state.popup = if state.popup == ActivePopup::Width {
                ActivePopup::None
            } else {
                ActivePopup::Width
            };
            InvalidateRect(state.hwnd, std::ptr::null(), 0);
        }
        ToolbarAction::Undo => undo(state),
        ToolbarAction::Redo => redo(state),
        ToolbarAction::Clear => clear_annotations(state),
        ToolbarAction::Copy => copy_to_clipboard(state, false),
        ToolbarAction::Save => save_as(state),
        ToolbarAction::QuickSave => quick_save(state),
        ToolbarAction::Ocr => run_ocr(state),
        ToolbarAction::Confirm => copy_to_clipboard(state, true),
        ToolbarAction::Cancel => {
            DestroyWindow(state.hwnd);
        }
    }
}

unsafe fn undo(state: &mut OverlayState) {
    commit_text_editor(state);
    state.history.undo();
    rebuild_scene_bgra(state);
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
}

unsafe fn redo(state: &mut OverlayState) {
    commit_text_editor(state);
    state.history.redo();
    rebuild_scene_bgra(state);
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
}

unsafe fn clear_annotations(state: &mut OverlayState) {
    commit_text_editor(state);
    state.history.clear();
    rebuild_scene_bgra(state);
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
}

unsafe fn try_compose(state: &mut OverlayState) -> Option<export::ComposedImage> {
    commit_text_editor(state);
    let Some(sel) = state.selection else {
        (state.cb.notify)("请先拖拽选择区域");
        return None;
    };
    if !sel.is_large_enough(4) {
        (state.cb.notify)("请先拖拽选择区域");
        return None;
    }
    match export::compose(&state.frame, sel, state.history.items()) {
        Ok(img) => Some(img),
        Err(err) => {
            set_topmost(state.hwnd, false);
            show_warning_box(state.hwnd, &format!("生成截图失败：{err}"));
            set_topmost(state.hwnd, true);
            None
        }
    }
}

unsafe fn copy_to_clipboard(state: &mut OverlayState, close_after: bool) {
    let Some(img) = try_compose(state) else {
        return;
    };
    match clipboard::copy_image(state.cb.clipboard_hwnd, &img) {
        Ok(()) => {
            (state.cb.notify)("已复制到剪贴板");
            if close_after {
                DestroyWindow(state.hwnd);
            }
        }
        Err(err) => {
            set_topmost(state.hwnd, false);
            show_warning_box(state.hwnd, &err);
            set_topmost(state.hwnd, true);
            activate_foreground(state.hwnd);
        }
    }
}

unsafe fn save_as(state: &mut OverlayState) {
    let Some(img) = try_compose(state) else {
        return;
    };
    let folder = resolve_directory(
        Some(&state.cb.settings.quick_save_directory),
        &default_pictures_dir(),
    );
    if let Err(err) = std::fs::create_dir_all(&folder) {
        set_topmost(state.hwnd, false);
        show_warning_box(state.hwnd, &format!("无法创建保存目录：{err}"));
        set_topmost(state.hwnd, true);
        return;
    }

    let default_name = create_file_name(LocalStamp::now(), "png", |_| false);
    let mut file_buf = vec![0u16; 1024];
    for (i, ch) in default_name.encode_utf16().take(file_buf.len() - 1).enumerate() {
        file_buf[i] = ch;
    }

    let filter: Vec<u16> = "PNG 图像 (*.png)\0*.png\0JPEG 图像 (*.jpg;*.jpeg)\0*.jpg;*.jpeg\0\0"
        .encode_utf16()
        .collect();
    let title = to_wide_null("保存截图");
    let def_ext = to_wide_null("png");
    let init_dir = to_wide_null(&folder.to_string_lossy());

    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = state.hwnd;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrInitialDir = init_dir.as_ptr();
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    set_topmost(state.hwnd, false);
    let accepted = GetSaveFileNameW(&mut ofn) != 0;
    set_topmost(state.hwnd, true);
    activate_foreground(state.hwnd);

    if !accepted {
        return;
    }

    let chosen = PathBuf::from(wide_buf_to_string(&file_buf));
    match export::save_to_file(&img, &chosen, state.cb.settings.jpeg_quality) {
        Ok(()) => {
            (state.cb.notify)(&format!("已保存到 {}", chosen.display()));
        }
        Err(err) => {
            set_topmost(state.hwnd, false);
            show_warning_box(state.hwnd, &format!("保存失败：{err}"));
            set_topmost(state.hwnd, true);
            activate_foreground(state.hwnd);
        }
    }
}

unsafe fn quick_save(state: &mut OverlayState) {
    let Some(img) = try_compose(state) else {
        return;
    };
    let folder = resolve_directory(
        Some(&state.cb.settings.quick_save_directory),
        &default_pictures_dir(),
    );
    if let Err(err) = std::fs::create_dir_all(&folder) {
        set_topmost(state.hwnd, false);
        show_warning_box(state.hwnd, &format!("快速保存失败：{err}"));
        set_topmost(state.hwnd, true);
        return;
    }

    let filename = create_file_name(LocalStamp::now(), "png", |cand| folder.join(cand).exists());
    let path = folder.join(filename);
    match export::save_to_file(&img, &path, state.cb.settings.jpeg_quality) {
        Ok(()) => {
            (state.cb.notify)(&format!("已快速保存到 {}", path.display()));
        }
        Err(err) => {
            set_topmost(state.hwnd, false);
            show_warning_box(state.hwnd, &format!("快速保存失败：{err}"));
            set_topmost(state.hwnd, true);
            activate_foreground(state.hwnd);
        }
    }
}

unsafe fn run_ocr(state: &mut OverlayState) {
    if !state.cb.ocr_client.is_configured() {
        (state.cb.notify)(NOT_DEPLOYED_MESSAGE);
        return;
    }
    if state.ocr_busy {
        return;
    }
    let Some(img) = try_compose(state) else {
        return;
    };
    let png = match export::encode_png(&img) {
        Ok(b) => b,
        Err(err) => {
            set_topmost(state.hwnd, false);
            show_warning_box(state.hwnd, &format!("文字识别失败：{err}"));
            set_topmost(state.hwnd, true);
            return;
        }
    };

    state.ocr_busy = true;
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
    let client = state.cb.ocr_client.clone();
    let alive = Arc::clone(&state.alive);
    let hwnd_val = state.hwnd as usize;

    thread::spawn(move || {
        let res = client.recognize(&png, "zh-CN");
        if alive.load(Ordering::SeqCst) {
            let boxed = Box::into_raw(Box::new(res));
            let posted = PostMessageW(hwnd_val as HWND, WM_APP_OCR_DONE, 0, boxed as isize);
            if posted == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    });
}

unsafe fn begin_text_edit(state: &mut OverlayState, pixel: PointD) {
    commit_text_editor(state);
    let s = dpi_scale(state.hwnd);
    let min_w = (150.0 * s) as i32;
    let min_h = (32.0 * s) as i32;
    let max_x = (state.frame.width - min_w - 8).max(8);
    let max_y = (state.frame.height - min_h - 8).max(8);
    let x = (pixel.x as i32).clamp(8, max_x);
    let y = (pixel.y as i32).clamp(8, max_y);

    state.text_origin = PointD::new(f64::from(x), f64::from(y));
    let font_px = font_size_for_thickness(state.thickness) as i32;

    if state.text_font != std::ptr::null_mut() {
        DeleteObject(state.text_font as _);
    }
    let dpi = window_dpi(state.hwnd);
    let pt = ((font_px as f32 * 72.0) / dpi.max(96) as f32).round() as i32;
    state.text_font = create_ui_font(pt.max(11), dpi, false);

    let cls = to_wide_null("EDIT");
    let edit = CreateWindowExW(
        0,
        cls.as_ptr(),
        std::ptr::null(),
        WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
        x,
        y,
        min_w,
        (font_px + 12).max(min_h),
        state.hwnd,
        0 as _,
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    if edit != std::ptr::null_mut() {
        SendMessageW(edit, WM_SETFONT, state.text_font as usize, 1);
        SetWindowSubclass(edit, Some(text_edit_subclass_proc), 1, state.hwnd as usize);
        SetFocus(edit);
        state.text_edit = edit;
    }
}

unsafe extern "system" fn text_edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid: usize,
    ref_data: usize,
) -> LRESULT {
    let parent = ref_data as HWND;
    if msg == WM_KEYDOWN {
        let vk = wparam as u32;
        let ctrl = is_key_down(VK_CONTROL);
        if vk == 0x1B {
            PostMessageW(parent, WM_APP_CANCEL_TEXT, 0, 0);
            return 0;
        }
        if vk == 0x0D && !ctrl {
            PostMessageW(parent, WM_APP_COMMIT_TEXT, 0, 0);
            return 0;
        }
        if ctrl && (vk == b'Z' as u32 || vk == b'Y' as u32 || vk == b'S' as u32 || vk == b'C' as u32)
        {
            PostMessageW(parent, WM_APP_TEXT_SHORTCUT, wparam, 0);
            return 0;
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

unsafe fn commit_text_editor(state: &mut OverlayState) {
    let edit = state.text_edit;
    if edit == std::ptr::null_mut() {
        return;
    }
    let len = GetWindowTextLengthW(edit);
    let mut text = if len > 0 {
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        wide_buf_to_string(&buf[..copied.max(0) as usize])
    } else {
        String::new()
    };
    let origin = state.text_origin;
    remove_text_editor(state);

    text = text.replace('\r', "").trim().to_string();
    if text.is_empty() {
        return;
    }
    let trimmed: String = text.chars().take(500).collect();
    state.history.add(AnnotationItem::Text {
        color: state.color,
        origin,
        text: trimmed,
        font_size: font_size_for_thickness(state.thickness),
    });
    rebuild_scene_bgra(state);
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
}

unsafe fn cancel_text_editor(state: &mut OverlayState) {
    remove_text_editor(state);
    InvalidateRect(state.hwnd, std::ptr::null(), 0);
}

unsafe fn remove_text_editor(state: &mut OverlayState) {
    let edit = state.text_edit;
    if edit != std::ptr::null_mut() {
        state.text_edit = std::ptr::null_mut();
        RemoveWindowSubclass(edit, Some(text_edit_subclass_proc), 1);
        DestroyWindow(edit);
        if state.hwnd != std::ptr::null_mut() {
            SetFocus(state.hwnd);
        }
    }
}

fn hit_toolbar_or_popup(state: &OverlayState, fx: f32, fy: f32) -> bool {
    state
        .popup_rect
        .map(|r| r.contains(fx, fy))
        .unwrap_or(false)
        || state
            .toolbar_rect
            .map(|r| r.contains(fx, fy))
            .unwrap_or(false)
}

unsafe fn update_hover_and_cursor(
    state: &mut OverlayState,
    fx: f32,
    fy: f32,
    pixel: PointD,
) {
    let prev_action = state.hover_action;
    let prev_popup = state.hover_popup;

    state.hover_action = None;
    state.hover_popup = None;
    state.hover_tooltip = None;

    if let Some(popup_rect) = state.popup_rect {
        if popup_rect.contains(fx, fy) {
            for (idx, item) in state.popup_items.iter().enumerate() {
                if item.rect.contains(fx, fy) {
                    state.hover_popup = Some(idx);
                    state.hover_tooltip = Some((item.tooltip.to_string(), item.rect));
                    break;
                }
            }
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
            if prev_action != state.hover_action || prev_popup != state.hover_popup {
                InvalidateRect(state.hwnd, std::ptr::null(), 0);
            }
            return;
        }
    }

    if let Some(tb_rect) = state.toolbar_rect {
        if tb_rect.contains(fx, fy) {
            let mut cursor = IDC_ARROW;
            for btn in &state.toolbar_buttons {
                if btn.rect.contains(fx, fy) {
                    state.hover_action = Some(btn.action);
                    state.hover_tooltip = Some((btn.tooltip.clone(), btn.rect));
                    if btn.enabled {
                        cursor = IDC_HAND;
                    }
                    break;
                }
            }
            SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
            if prev_action != state.hover_action || prev_popup != state.hover_popup {
                InvalidateRect(state.hwnd, std::ptr::null(), 0);
            }
            return;
        }
    }

    if prev_action.is_some() || prev_popup.is_some() {
        InvalidateRect(state.hwnd, std::ptr::null(), 0);
    }

    if let Some(sel) = state.selection {
        if sel.is_large_enough(4) && state.tool == AnnotationTool::Select {
            let handle = hit_test_handle(state, fx, fy);
            if handle != ResizeHandle::None {
                let idc = match handle {
                    ResizeHandle::North | ResizeHandle::South => IDC_SIZENS,
                    ResizeHandle::East | ResizeHandle::West => IDC_SIZEWE,
                    ResizeHandle::NorthEast | ResizeHandle::SouthWest => IDC_SIZENESW,
                    ResizeHandle::NorthWest | ResizeHandle::SouthEast => IDC_SIZENWSE,
                    ResizeHandle::None => IDC_CROSS,
                };
                SetCursor(LoadCursorW(std::ptr::null_mut(), idc));
                return;
            }
            if sel.contains(pixel.x, pixel.y) {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL));
                return;
            }
        }
    }

    let idc = if state.tool == AnnotationTool::Text {
        IDC_IBEAM
    } else {
        IDC_CROSS
    };
    SetCursor(LoadCursorW(std::ptr::null_mut(), idc));
}

fn hit_test_handle(state: &OverlayState, fx: f32, fy: f32) -> ResizeHandle {
    if state.tool != AnnotationTool::Select {
        return ResizeHandle::None;
    }
    let Some(sel) = state.selection else {
        return ResizeHandle::None;
    };
    if !sel.is_large_enough(4) {
        return ResizeHandle::None;
    }
    let s = dpi_scale(state.hwnd);
    let tol = 10.0 * s;
    let l = sel.x as f32;
    let t = sel.y as f32;
    let r = sel.right() as f32;
    let b = sel.bottom() as f32;
    let mx = (l + r) * 0.5;
    let my = (t + b) * 0.5;

    let handles = [
        (l, t, ResizeHandle::NorthWest),
        (mx, t, ResizeHandle::North),
        (r, t, ResizeHandle::NorthEast),
        (r, my, ResizeHandle::East),
        (r, b, ResizeHandle::SouthEast),
        (mx, b, ResizeHandle::South),
        (l, b, ResizeHandle::SouthWest),
        (l, my, ResizeHandle::West),
    ];

    for (hx, hy, h) in handles {
        if (fx - hx).abs() <= tol && (fy - hy).abs() <= tol {
            return h;
        }
    }
    ResizeHandle::None
}

unsafe fn paint_overlay(state: &mut OverlayState) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(state.hwnd, &mut ps);

    std::ptr::copy_nonoverlapping(
        state.scene_bgra.as_ptr(),
        state.back.bits,
        state.back.byte_len,
    );

    if let Some(gfx) = Graphics::from_hdc(state.back.hdc) {
        let fw = state.frame.width as f32;
        let fh = state.frame.height as f32;
        let s = dpi_scale(state.hwnd);

        if let Some(draft) = &state.draft {
            if let Some(sel) = state.selection {
                gfx.set_clip_rect(sel.x as f32, sel.y as f32, sel.width as f32, sel.height as f32);
            }
            painter::paint_item(&gfx, &state.frame, draft, 0.0, 0.0);
            gfx.reset_clip();
        }

        let valid_sel = state.selection.filter(|r| r.is_large_enough(4));
        if let Some(sel) = valid_sel {
            let sx = sel.x as f32;
            let sy = sel.y as f32;
            let sw = sel.width as f32;
            let sh = sel.height as f32;
            let sr = sx + sw;
            let sb = sy + sh;

            // Dim outside selection
            gfx.fill_rect(0x7300_0000, 0.0, 0.0, fw, sy.max(0.0));
            gfx.fill_rect(0x7300_0000, 0.0, sy, sx.max(0.0), sh);
            gfx.fill_rect(0x7300_0000, sr, sy, (fw - sr).max(0.0), sh);
            gfx.fill_rect(0x7300_0000, 0.0, sb, fw, (fh - sb).max(0.0));

            // Selection halo + accent border
            gfx.draw_rect(0xFFFF_FFFF, 3.0 * s, sx, sy, sw, sh);
            gfx.draw_rect(0xFF12_B36A, 1.5 * s, sx, sy, sw, sh);

            if state.tool == AnnotationTool::Select {
                paint_handles(&gfx, sel, s);
            }
            paint_size_badge(&gfx, sel, s);
            paint_toolbar_and_popups(state, &gfx, sel, s);
        } else {
            gfx.fill_rect(0x7300_0000, 0.0, 0.0, fw, fh);
            paint_hint_banner(&gfx, fw, s);
            state.toolbar_rect = None;
            state.popup_rect = None;
            state.toolbar_buttons.clear();
            state.popup_items.clear();
        }
    }

    BitBlt(
        hdc,
        0,
        0,
        state.frame.width,
        state.frame.height,
        state.back.hdc,
        0,
        0,
        SRCCOPY,
    );
    EndPaint(state.hwnd, &ps);
}

fn paint_handles(gfx: &Graphics, sel: PixelRect, s: f32) {
    let size = 10.0 * s;
    let half = size * 0.5;
    let l = sel.x as f32;
    let t = sel.y as f32;
    let r = sel.right() as f32;
    let b = sel.bottom() as f32;
    let mx = (l + r) * 0.5;
    let my = (t + b) * 0.5;
    let pts = [
        (l, t),
        (mx, t),
        (r, t),
        (r, my),
        (r, b),
        (mx, b),
        (l, b),
        (l, my),
    ];
    for (x, y) in pts {
        gfx.fill_round_rect(0xFFFF_FFFF, x - half, y - half, size, size, 1.5 * s);
        gfx.draw_round_rect(0xFF12_B36A, 1.5 * s, x - half, y - half, size, size, 1.5 * s);
    }
}

fn paint_size_badge(gfx: &Graphics, sel: PixelRect, s: f32) {
    let label = format!("{} × {}", sel.width, sel.height);
    let font_px = 12.0 * s;
    let (tw, th) = gfx.measure_text(&label, font_px, false);
    let bw = tw + 16.0 * s;
    let bh = th.max(16.0 * s) + 8.0 * s;
    let bx = (sel.x as f32).max(6.0 * s);
    let mut by = (sel.y as f32) - bh - 6.0 * s;
    if by < 6.0 * s {
        by = (sel.y as f32) + 6.0 * s;
    }
    gfx.fill_round_rect(0xE611_1111, bx, by, bw, bh, 4.0 * s);
    gfx.draw_text(&label, font_px, false, 0xFFFF_FFFF, bx, by, bw, bh, true);
}

fn paint_hint_banner(gfx: &Graphics, full_w: f32, s: f32) {
    let msg = "拖拽选择截图区域 · Esc 取消 · 双击或 Enter 完成并复制";
    let font_px = 13.0 * s;
    let (tw, th) = gfx.measure_text(msg, font_px, false);
    let bw = tw + 32.0 * s;
    let bh = th.max(20.0 * s) + 16.0 * s;
    let bx = ((full_w - bw) * 0.5).max(8.0 * s);
    let by = 28.0 * s;
    gfx.fill_round_rect(0xE611_1111, bx, by, bw, bh, 8.0 * s);
    gfx.draw_text(msg, font_px, false, 0xFFFF_FFFF, bx, by, bw, bh, true);
}

fn paint_toolbar_and_popups(state: &mut OverlayState, gfx: &Graphics, sel: PixelRect, s: f32) {
    #[derive(Clone)]
    enum Spec<'a> {
        Btn {
            label: &'a str,
            action: ToolbarAction,
            tooltip: String,
            enabled: bool,
            active: bool,
            accent: bool,
            color_dot: Option<RgbColor>,
        },
        Sep,
    }

    let ocr_cfg = state.cb.ocr_client.is_configured();
    let ocr_label = if state.ocr_busy {
        "识别中…"
    } else if ocr_cfg {
        "OCR"
    } else {
        "OCR 尚未部署"
    };
    let ocr_tip = if ocr_cfg {
        "调用 xiaomi-OCR-0 识别选区中的文字"
    } else {
        "OCR 尚未部署。可在设置里填写服务地址。"
    };

    let specs = vec![
        Spec::Btn {
            label: "选择",
            action: ToolbarAction::Tool(AnnotationTool::Select),
            tooltip: "移动或调整选区".to_string(),
            enabled: true,
            active: state.tool == AnnotationTool::Select,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "矩形",
            action: ToolbarAction::Tool(AnnotationTool::Rectangle),
            tooltip: "绘制矩形。按住 Shift 为正方形".to_string(),
            enabled: true,
            active: state.tool == AnnotationTool::Rectangle,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "椭圆",
            action: ToolbarAction::Tool(AnnotationTool::Ellipse),
            tooltip: "绘制椭圆。按住 Shift 为圆形".to_string(),
            enabled: true,
            active: state.tool == AnnotationTool::Ellipse,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "箭头",
            action: ToolbarAction::Tool(AnnotationTool::Arrow),
            tooltip: "绘制箭头。按住 Shift 吸附角度".to_string(),
            enabled: true,
            active: state.tool == AnnotationTool::Arrow,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "画笔",
            action: ToolbarAction::Tool(AnnotationTool::Pen),
            tooltip: "自由绘制".to_string(),
            enabled: true,
            active: state.tool == AnnotationTool::Pen,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "马赛克",
            action: ToolbarAction::Tool(AnnotationTool::Mosaic),
            tooltip: "像素化选中的区域".to_string(),
            enabled: true,
            active: state.tool == AnnotationTool::Mosaic,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "文字",
            action: ToolbarAction::Tool(AnnotationTool::Text),
            tooltip: "单击选区添加文字".to_string(),
            enabled: true,
            active: state.tool == AnnotationTool::Text,
            accent: false,
            color_dot: None,
        },
        Spec::Sep,
        Spec::Btn {
            label: "颜色",
            action: ToolbarAction::ColorPicker,
            tooltip: "选择颜色".to_string(),
            enabled: true,
            active: state.popup == ActivePopup::Color,
            accent: false,
            color_dot: Some(state.color),
        },
        Spec::Btn {
            label: "线宽",
            action: ToolbarAction::WidthPicker,
            tooltip: format!("当前线宽：{}", thickness_name(state.thickness)),
            enabled: true,
            active: state.popup == ActivePopup::Width,
            accent: false,
            color_dot: None,
        },
        Spec::Sep,
        Spec::Btn {
            label: "撤销",
            action: ToolbarAction::Undo,
            tooltip: "撤销 (Ctrl+Z)".to_string(),
            enabled: state.history.can_undo(),
            active: false,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "重做",
            action: ToolbarAction::Redo,
            tooltip: "重做 (Ctrl+Y)".to_string(),
            enabled: state.history.can_redo(),
            active: false,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "清除",
            action: ToolbarAction::Clear,
            tooltip: "清除全部标注".to_string(),
            enabled: state.history.has_items(),
            active: false,
            accent: false,
            color_dot: None,
        },
        Spec::Sep,
        Spec::Btn {
            label: "复制",
            action: ToolbarAction::Copy,
            tooltip: "复制到剪贴板 (Ctrl+C)".to_string(),
            enabled: true,
            active: false,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "保存",
            action: ToolbarAction::Save,
            tooltip: "保存到文件 (Ctrl+S)".to_string(),
            enabled: true,
            active: false,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: "快存",
            action: ToolbarAction::QuickSave,
            tooltip: "快速保存到“图片\\xPrtSc”".to_string(),
            enabled: true,
            active: false,
            accent: false,
            color_dot: None,
        },
        Spec::Btn {
            label: ocr_label,
            action: ToolbarAction::Ocr,
            tooltip: ocr_tip.to_string(),
            enabled: ocr_cfg && !state.ocr_busy,
            active: false,
            accent: false,
            color_dot: None,
        },
        Spec::Sep,
        Spec::Btn {
            label: "完成",
            action: ToolbarAction::Confirm,
            tooltip: "复制到剪贴板并关闭 (Enter)".to_string(),
            enabled: true,
            active: false,
            accent: true,
            color_dot: None,
        },
        Spec::Btn {
            label: "取消",
            action: ToolbarAction::Cancel,
            tooltip: "放弃本次截图 (Esc)".to_string(),
            enabled: true,
            active: false,
            accent: false,
            color_dot: None,
        },
    ];

    let font_px = 12.0 * s;
    let pad_x = 6.0 * s;
    let pad_y = 4.0 * s;
    let btn_h = 32.0 * s;
    let btn_gap = 4.0 * s;
    let sep_w = 13.0 * s;
    let dot_d = 12.0 * s;

    let mut widths = Vec::with_capacity(specs.len());
    let mut total_w = pad_x * 2.0;
    for (idx, item) in specs.iter().enumerate() {
        let w = match item {
            Spec::Sep => sep_w,
            Spec::Btn {
                label, color_dot, ..
            } => {
                let (tw, _) = gfx.measure_text(label, font_px, false);
                let extra = if color_dot.is_some() { dot_d + 6.0 * s } else { 0.0 };
                (tw + 16.0 * s + extra).max(36.0 * s)
            }
        };
        widths.push(w);
        total_w += w;
        if idx + 1 < specs.len() {
            total_w += btn_gap;
        }
    }

    let tb_h = btn_h + pad_y * 2.0;
    let fw = state.frame.width as f32;
    let fh = state.frame.height as f32;
    let margin = 8.0 * s;

    let mut tb_x = (sel.right() as f32) - total_w;
    if tb_x < margin {
        tb_x = margin;
    }
    if tb_x + total_w > fw - margin {
        tb_x = (fw - total_w - margin).max(margin);
    }

    let mut tb_y = (sel.bottom() as f32) + 10.0 * s;
    if tb_y + tb_h > fh - margin {
        tb_y = (sel.y as f32) - tb_h - 10.0 * s;
    }
    if tb_y < margin {
        tb_y = ((sel.bottom() as f32) - tb_h - margin).max(margin);
    }

    // Subtle drop shadow + white rounded pill
    gfx.fill_round_rect(
        0x3300_0000,
        tb_x + 1.0 * s,
        tb_y + 2.0 * s,
        total_w,
        tb_h,
        10.0 * s,
    );
    gfx.fill_round_rect(0xFFFF_FFFF, tb_x, tb_y, total_w, tb_h, 10.0 * s);
    gfx.draw_round_rect(0xFFE5_E7EB, 1.0 * s, tb_x, tb_y, total_w, tb_h, 10.0 * s);

    state.toolbar_rect = Some(FRect {
        x: tb_x,
        y: tb_y,
        w: total_w,
        h: tb_h,
    });
    state.toolbar_buttons.clear();

    let mut cursor_x = tb_x + pad_x;
    let btn_y = tb_y + pad_y;
    let mut color_btn_rect = None;
    let mut width_btn_rect = None;

    for (idx, item) in specs.into_iter().enumerate() {
        let w = widths[idx];
        match item {
            Spec::Sep => {
                let sx = cursor_x + sep_w * 0.5;
                gfx.fill_rect(0xFFE5_E7EB, sx, btn_y + 7.0 * s, 1.0 * s, 18.0 * s);
            }
            Spec::Btn {
                label,
                action,
                tooltip,
                enabled,
                active,
                accent,
                color_dot,
            } => {
                let rect = FRect {
                    x: cursor_x,
                    y: btn_y,
                    w,
                    h: btn_h,
                };
                if action == ToolbarAction::ColorPicker {
                    color_btn_rect = Some(rect);
                } else if action == ToolbarAction::WidthPicker {
                    width_btn_rect = Some(rect);
                }
                let hovered = enabled && state.hover_action == Some(action);
                let bg = if accent {
                    if hovered {
                        0xFF0E_9B5A
                    } else {
                        0xFF12_B36A
                    }
                } else if active {
                    0xFFE7_F7EF
                } else if hovered {
                    0xFFF3_F4F6
                } else {
                    0xFFFF_FFFF
                };
                gfx.fill_round_rect(bg, rect.x, rect.y, rect.w, rect.h, 6.0 * s);

                let fg = if accent {
                    0xFFFF_FFFF
                } else if !enabled {
                    0x7311_1827
                } else if active {
                    0xFF12_B36A
                } else {
                    0xFF11_1827
                };

                if let Some(dot) = color_dot {
                    let dx = rect.x + 8.0 * s;
                    let dy = rect.y + (rect.h - dot_d) * 0.5;
                    gfx.fill_ellipse(dot.argb(255), dx, dy, dot_d, dot_d);
                    gfx.draw_ellipse(0xFFE5_E7EB, 1.0 * s, dx, dy, dot_d, dot_d);
                    gfx.draw_text(
                        label,
                        font_px,
                        active,
                        fg,
                        dx + dot_d + 4.0 * s,
                        rect.y,
                        rect.w - (dot_d + 12.0 * s),
                        rect.h,
                        true,
                    );
                } else {
                    gfx.draw_text(label, font_px, active, fg, rect.x, rect.y, rect.w, rect.h, true);
                }

                state.toolbar_buttons.push(HitButton {
                    rect,
                    action,
                    tooltip,
                    enabled,
                });
            }
        }
        cursor_x += w + btn_gap;
    }

    // Popups
    state.popup_rect = None;
    state.popup_items.clear();

    match state.popup {
        ActivePopup::Color => {
            if let Some(anchor) = color_btn_rect {
                paint_color_popup(state, gfx, anchor, tb_y, tb_h, fh, fw, s);
            }
        }
        ActivePopup::Width => {
            if let Some(anchor) = width_btn_rect {
                paint_width_popup(state, gfx, anchor, tb_y, tb_h, fh, fw, s);
            }
        }
        ActivePopup::None => {}
    }

    if let Some((tip, anchor)) = &state.hover_tooltip {
        if state.popup == ActivePopup::None {
            paint_tooltip(gfx, tip, *anchor, fh, fw, s);
        }
    }
}

fn paint_color_popup(
    state: &mut OverlayState,
    gfx: &Graphics,
    anchor: FRect,
    tb_y: f32,
    tb_h: f32,
    fh: f32,
    fw: f32,
    s: f32,
) {
    let cell = 36.0 * s;
    let gap = 6.0 * s;
    let pad = 8.0 * s;
    let pw = pad * 2.0 + cell * 4.0 + gap * 3.0;
    let ph = pad * 2.0 + cell * 2.0 + gap;
    let px = anchor.x.clamp(8.0 * s, (fw - pw - 8.0 * s).max(8.0 * s));
    let mut py = tb_y + tb_h + 6.0 * s;
    if py + ph > fh - 8.0 * s {
        py = (tb_y - ph - 6.0 * s).max(8.0 * s);
    }

    gfx.fill_round_rect(0x3300_0000, px + 1.0 * s, py + 2.0 * s, pw, ph, 8.0 * s);
    gfx.fill_round_rect(0xFFFF_FFFF, px, py, pw, ph, 8.0 * s);
    gfx.draw_round_rect(0xFFE5_E7EB, 1.0 * s, px, py, pw, ph, 8.0 * s);

    state.popup_rect = Some(FRect {
        x: px,
        y: py,
        w: pw,
        h: ph,
    });

    for (idx, (color, name)) in PALETTE.iter().enumerate() {
        let col = (idx % 4) as f32;
        let row = (idx / 4) as f32;
        let rx = px + pad + col * (cell + gap);
        let ry = py + pad + row * (cell + gap);
        let rect = FRect {
            x: rx,
            y: ry,
            w: cell,
            h: cell,
        };
        let hovered = state.hover_popup == Some(idx);
        let selected = *color == state.color;
        let bg = if selected {
            0xFFE7_F7EF
        } else if hovered {
            0xFFF3_F4F6
        } else {
            0xFFFF_FFFF
        };
        gfx.fill_round_rect(bg, rx, ry, cell, cell, 6.0 * s);

        let d = 18.0 * s;
        let dx = rx + (cell - d) * 0.5;
        let dy = ry + (cell - d) * 0.5;
        gfx.fill_ellipse(color.argb(255), dx, dy, d, d);
        if color.r > 240 && color.g > 240 && color.b > 240 {
            gfx.draw_ellipse(0xFFD1_D5DB, 1.0 * s, dx, dy, d, d);
        }
        state.popup_items.push(HitPopupItem {
            rect,
            choice: PopupChoice::Color(idx),
            tooltip: name,
        });
    }
}

fn paint_width_popup(
    state: &mut OverlayState,
    gfx: &Graphics,
    anchor: FRect,
    tb_y: f32,
    tb_h: f32,
    fh: f32,
    fw: f32,
    s: f32,
) {
    let bw = 48.0 * s;
    let bh = 32.0 * s;
    let gap = 6.0 * s;
    let pad = 8.0 * s;
    let pw = pad * 2.0 + bw * 3.0 + gap * 2.0;
    let ph = pad * 2.0 + bh;
    let px = anchor.x.clamp(8.0 * s, (fw - pw - 8.0 * s).max(8.0 * s));
    let mut py = tb_y + tb_h + 6.0 * s;
    if py + ph > fh - 8.0 * s {
        py = (tb_y - ph - 6.0 * s).max(8.0 * s);
    }

    gfx.fill_round_rect(0x3300_0000, px + 1.0 * s, py + 2.0 * s, pw, ph, 8.0 * s);
    gfx.fill_round_rect(0xFFFF_FFFF, px, py, pw, ph, 8.0 * s);
    gfx.draw_round_rect(0xFFE5_E7EB, 1.0 * s, px, py, pw, ph, 8.0 * s);

    state.popup_rect = Some(FRect {
        x: px,
        y: py,
        w: pw,
        h: ph,
    });

    for (idx, (thick, name)) in THICKNESS_OPTIONS.iter().enumerate() {
        let rx = px + pad + (idx as f32) * (bw + gap);
        let ry = py + pad;
        let rect = FRect {
            x: rx,
            y: ry,
            w: bw,
            h: bh,
        };
        let selected = (state.thickness - *thick).abs() < 0.1;
        let hovered = state.hover_popup == Some(idx);
        let bg = if selected {
            0xFFE7_F7EF
        } else if hovered {
            0xFFF3_F4F6
        } else {
            0xFFFF_FFFF
        };
        let fg = if selected { 0xFF12_B36A } else { 0xFF11_1827 };
        gfx.fill_round_rect(bg, rx, ry, bw, bh, 6.0 * s);
        gfx.draw_text(name, 12.0 * s, selected, fg, rx, ry, bw, bh, true);
        state.popup_items.push(HitPopupItem {
            rect,
            choice: PopupChoice::Thickness(idx),
            tooltip: name,
        });
    }
}

fn paint_tooltip(gfx: &Graphics, text: &str, anchor: FRect, fh: f32, fw: f32, s: f32) {
    let font_px = 11.5 * s;
    let (tw, th) = gfx.measure_text(text, font_px, false);
    let w = tw + 16.0 * s;
    let h = th.max(16.0 * s) + 8.0 * s;
    let x = anchor.x.clamp(8.0 * s, (fw - w - 8.0 * s).max(8.0 * s));
    let mut y = anchor.y + anchor.h + 8.0 * s;
    if y + h > fh - 8.0 * s {
        y = (anchor.y - h - 8.0 * s).max(8.0 * s);
    }
    gfx.fill_round_rect(0xE611_1111, x, y, w, h, 5.0 * s);
    gfx.draw_text(text, font_px, false, 0xFFFF_FFFF, x, y, w, h, true);
}
