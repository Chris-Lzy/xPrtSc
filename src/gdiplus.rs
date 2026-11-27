//! Minimal, safe RAII bindings to the built-in Windows GDI+ flat API (`gdiplus.dll`).

use core::ffi::c_void;
use windows_sys::Win32::Graphics::Gdi::HDC;

#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: usize,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GpPointF {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GpRectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

const UNIT_PIXEL: i32 = 2;
const SMOOTHING_ANTI_ALIAS: i32 = 4;
const TEXT_HINT_CLEARTYPE_GRID: i32 = 5;
const LINE_CAP_ROUND: i32 = 2;
const LINE_JOIN_ROUND: i32 = 2;
const FILL_MODE_ALTERNATE: i32 = 0;
const FILL_MODE_WINDING: i32 = 1;
const COMBINE_MODE_REPLACE: i32 = 0;
pub const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: *mut c_void,
    ) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(hdc: HDC, graphics: *mut *mut c_void) -> i32;
    fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
    fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipSetTextRenderingHint(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipSetClipRect(
        graphics: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        combine_mode: i32,
    ) -> i32;
    fn GdipResetClip(graphics: *mut c_void) -> i32;

    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    fn GdipDeletePen(pen: *mut c_void) -> i32;
    fn GdipSetPenStartCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipSetPenEndCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipSetPenLineJoin(pen: *mut c_void, join: i32) -> i32;

    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    fn GdipDeleteBrush(brush: *mut c_void) -> i32;

    fn GdipDrawRectangle(
        graphics: *mut c_void,
        pen: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    fn GdipFillRectangle(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    fn GdipDrawEllipse(
        graphics: *mut c_void,
        pen: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    fn GdipFillEllipse(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    fn GdipDrawLine(
        graphics: *mut c_void,
        pen: *mut c_void,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> i32;
    fn GdipDrawLines(
        graphics: *mut c_void,
        pen: *mut c_void,
        points: *const GpPointF,
        count: i32,
    ) -> i32;
    fn GdipFillPolygon(
        graphics: *mut c_void,
        brush: *mut c_void,
        points: *const GpPointF,
        count: i32,
        fill_mode: i32,
    ) -> i32;

    fn GdipCreatePath(brush_mode: i32, path: *mut *mut c_void) -> i32;
    fn GdipDeletePath(path: *mut c_void) -> i32;
    fn GdipAddPathArc(
        path: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        start_angle: f32,
        sweep_angle: f32,
    ) -> i32;
    fn GdipClosePathFigure(path: *mut c_void) -> i32;
    fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;

    fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *mut u8,
        bitmap: *mut *mut c_void,
    ) -> i32;
    fn GdipGetImageGraphicsContext(image: *mut c_void, graphics: *mut *mut c_void) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;

    fn GdipCreateFontFamilyFromName(
        name: *const u16,
        font_collection: *mut c_void,
        font_family: *mut *mut c_void,
    ) -> i32;
    fn GdipDeleteFontFamily(font_family: *mut c_void) -> i32;
    fn GdipCreateFont(
        font_family: *const c_void,
        em_size: f32,
        style: i32,
        unit: i32,
        font: *mut *mut c_void,
    ) -> i32;
    fn GdipDeleteFont(font: *mut c_void) -> i32;
    fn GdipStringFormatGetGenericTypographic(format: *mut *mut c_void) -> i32;
    fn GdipCreateStringFormat(
        format_attributes: i32,
        language: u16,
        format: *mut *mut c_void,
    ) -> i32;
    fn GdipDeleteStringFormat(format: *mut c_void) -> i32;
    fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> i32;
    fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> i32;
    fn GdipDrawString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *const c_void,
        layout_rect: *const GpRectF,
        string_format: *const c_void,
        brush: *const c_void,
    ) -> i32;
    fn GdipMeasureString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *const c_void,
        layout_rect: *const GpRectF,
        string_format: *const c_void,
        bounding_box: *mut GpRectF,
        codepoints_fitted: *mut i32,
        lines_filled: *mut i32,
    ) -> i32;
}

pub struct GdiplusGuard {
    token: usize,
}

impl GdiplusGuard {
    pub fn startup() -> Result<Self, String> {
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: 0,
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        let status = unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) };
        if status != 0 {
            return Err(format!("GdiplusStartup 失败 ({status})"));
        }
        Ok(Self { token })
    }
}

impl Drop for GdiplusGuard {
    fn drop(&mut self) {
        if self.token != 0 {
            unsafe { GdiplusShutdown(self.token) };
            self.token = 0;
        }
    }
}

pub struct Graphics {
    ptr: *mut c_void,
}

impl Graphics {
    pub fn from_hdc(hdc: HDC) -> Option<Self> {
        let mut ptr = std::ptr::null_mut();
        if unsafe { GdipCreateFromHDC(hdc, &mut ptr) } == 0 && !ptr.is_null() {
            unsafe {
                GdipSetSmoothingMode(ptr, SMOOTHING_ANTI_ALIAS);
                GdipSetTextRenderingHint(ptr, TEXT_HINT_CLEARTYPE_GRID);
            }
            Some(Self { ptr })
        } else {
            None
        }
    }

    pub fn from_bitmap(bitmap: &ScanBitmap) -> Option<Self> {
        let mut ptr = std::ptr::null_mut();
        if unsafe { GdipGetImageGraphicsContext(bitmap.ptr, &mut ptr) } == 0 && !ptr.is_null() {
            unsafe {
                GdipSetSmoothingMode(ptr, SMOOTHING_ANTI_ALIAS);
                GdipSetTextRenderingHint(ptr, TEXT_HINT_CLEARTYPE_GRID);
            }
            Some(Self { ptr })
        } else {
            None
        }
    }

    pub fn set_clip_rect(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { GdipSetClipRect(self.ptr, x, y, w, h, COMBINE_MODE_REPLACE) };
    }

    pub fn reset_clip(&self) {
        unsafe { GdipResetClip(self.ptr) };
    }

    pub fn fill_rect(&self, argb: u32, x: f32, y: f32, w: f32, h: f32) {
        if let Some(brush) = SolidBrush::new(argb) {
            unsafe { GdipFillRectangle(self.ptr, brush.ptr, x, y, w, h) };
        }
    }

    pub fn draw_rect(&self, argb: u32, width: f32, x: f32, y: f32, w: f32, h: f32) {
        if let Some(pen) = Pen::round(argb, width) {
            unsafe { GdipDrawRectangle(self.ptr, pen.ptr, x, y, w, h) };
        }
    }

    pub fn draw_ellipse(&self, argb: u32, width: f32, x: f32, y: f32, w: f32, h: f32) {
        if let Some(pen) = Pen::round(argb, width) {
            unsafe { GdipDrawEllipse(self.ptr, pen.ptr, x, y, w, h) };
        }
    }

    pub fn fill_ellipse(&self, argb: u32, x: f32, y: f32, w: f32, h: f32) {
        if let Some(brush) = SolidBrush::new(argb) {
            unsafe { GdipFillEllipse(self.ptr, brush.ptr, x, y, w, h) };
        }
    }

    pub fn draw_line(&self, argb: u32, width: f32, x1: f32, y1: f32, x2: f32, y2: f32) {
        if let Some(pen) = Pen::round(argb, width) {
            unsafe { GdipDrawLine(self.ptr, pen.ptr, x1, y1, x2, y2) };
        }
    }

    pub fn draw_lines(&self, argb: u32, width: f32, pts: &[GpPointF]) {
        if pts.len() < 2 {
            return;
        }
        if let Some(pen) = Pen::round(argb, width) {
            unsafe { GdipDrawLines(self.ptr, pen.ptr, pts.as_ptr(), pts.len() as i32) };
        }
    }

    pub fn fill_polygon(&self, argb: u32, pts: &[GpPointF]) {
        if pts.len() < 3 {
            return;
        }
        if let Some(brush) = SolidBrush::new(argb) {
            unsafe {
                GdipFillPolygon(
                    self.ptr,
                    brush.ptr,
                    pts.as_ptr(),
                    pts.len() as i32,
                    FILL_MODE_WINDING,
                )
            };
        }
    }

    pub fn fill_round_rect(&self, argb: u32, x: f32, y: f32, w: f32, h: f32, r: f32) {
        if let (Some(path), Some(brush)) = (rounded_rect_path(x, y, w, h, r), SolidBrush::new(argb))
        {
            unsafe { GdipFillPath(self.ptr, brush.ptr, path.ptr) };
        }
    }

    pub fn draw_round_rect(
        &self,
        argb: u32,
        stroke: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
    ) {
        if let (Some(path), Some(pen)) = (rounded_rect_path(x, y, w, h, r), Pen::round(argb, stroke))
        {
            unsafe { GdipDrawPath(self.ptr, pen.ptr, path.ptr) };
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        font_size_px: f32,
        bold: bool,
        argb: u32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        center: bool,
    ) {
        let Some(font) = UiFont::new(font_size_px, bold) else {
            return;
        };
        let Some(fmt) = StringFormat::new(center) else {
            return;
        };
        let Some(brush) = SolidBrush::new(argb) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return;
        }
        let rect = GpRectF {
            x,
            y,
            width: w,
            height: h,
        };
        unsafe {
            GdipDrawString(
                self.ptr,
                wide.as_ptr(),
                wide.len() as i32,
                font.ptr,
                &rect,
                fmt.ptr,
                brush.ptr,
            );
        }
    }

    pub fn measure_text(&self, text: &str, font_size_px: f32, bold: bool) -> (f32, f32) {
        let Some(font) = UiFont::new(font_size_px, bold) else {
            return (0.0, 0.0);
        };
        let Some(fmt) = StringFormat::new(false) else {
            return (0.0, 0.0);
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return (0.0, 0.0);
        }
        let layout = GpRectF {
            x: 0.0,
            y: 0.0,
            width: 4000.0,
            height: 1000.0,
        };
        let mut bbox = GpRectF {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
        let mut fitted = 0;
        let mut lines = 0;
        unsafe {
            GdipMeasureString(
                self.ptr,
                wide.as_ptr(),
                wide.len() as i32,
                font.ptr,
                &layout,
                fmt.ptr,
                &mut bbox,
                &mut fitted,
                &mut lines,
            );
        }
        (bbox.width, bbox.height)
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { GdipDeleteGraphics(self.ptr) };
        }
    }
}

pub struct ScanBitmap {
    ptr: *mut c_void,
}

impl ScanBitmap {
    /// Safety: `buf` must stay alive and unmoved for the lifetime of `ScanBitmap`.
    pub unsafe fn from_bgra_mut(width: i32, height: i32, buf: &mut [u8]) -> Option<Self> {
        let mut ptr = std::ptr::null_mut();
        if GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            PIXEL_FORMAT_32BPP_ARGB,
            buf.as_mut_ptr(),
            &mut ptr,
        ) == 0
            && !ptr.is_null()
        {
            Some(Self { ptr })
        } else {
            None
        }
    }
}

impl Drop for ScanBitmap {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { GdipDisposeImage(self.ptr) };
        }
    }
}

struct Pen {
    ptr: *mut c_void,
}

impl Pen {
    fn round(argb: u32, width: f32) -> Option<Self> {
        let mut ptr = std::ptr::null_mut();
        if unsafe { GdipCreatePen1(argb, width.max(1.0), UNIT_PIXEL, &mut ptr) } == 0
            && !ptr.is_null()
        {
            unsafe {
                GdipSetPenStartCap(ptr, LINE_CAP_ROUND);
                GdipSetPenEndCap(ptr, LINE_CAP_ROUND);
                GdipSetPenLineJoin(ptr, LINE_JOIN_ROUND);
            }
            Some(Self { ptr })
        } else {
            None
        }
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { GdipDeletePen(self.ptr) };
        }
    }
}

struct SolidBrush {
    ptr: *mut c_void,
}

impl SolidBrush {
    fn new(argb: u32) -> Option<Self> {
        let mut ptr = std::ptr::null_mut();
        if unsafe { GdipCreateSolidFill(argb, &mut ptr) } == 0 && !ptr.is_null() {
            Some(Self { ptr })
        } else {
            None
        }
    }
}

impl Drop for SolidBrush {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { GdipDeleteBrush(self.ptr) };
        }
    }
}

struct GpPath {
    ptr: *mut c_void,
}

impl Drop for GpPath {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { GdipDeletePath(self.ptr) };
        }
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<GpPath> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let radius = r.max(0.0).min(w * 0.5).min(h * 0.5);
    let mut ptr = std::ptr::null_mut();
    if unsafe { GdipCreatePath(FILL_MODE_ALTERNATE, &mut ptr) } != 0 || ptr.is_null() {
        return None;
    }
    let d = radius * 2.0;
    unsafe {
        if d <= 0.5 {
            GdipAddPathArc(ptr, x, y, 1.0, 1.0, 180.0, 90.0);
            GdipAddPathArc(ptr, x + w - 1.0, y, 1.0, 1.0, 270.0, 90.0);
            GdipAddPathArc(ptr, x + w - 1.0, y + h - 1.0, 1.0, 1.0, 0.0, 90.0);
            GdipAddPathArc(ptr, x, y + h - 1.0, 1.0, 1.0, 90.0, 90.0);
        } else {
            GdipAddPathArc(ptr, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(ptr, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(ptr, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(ptr, x, y + h - d, d, d, 90.0, 90.0);
        }
        GdipClosePathFigure(ptr);
    }
    Some(GpPath { ptr })
}

struct UiFont {
    family: *mut c_void,
    ptr: *mut c_void,
}

impl UiFont {
    fn new(size_px: f32, bold: bool) -> Option<Self> {
        let mut family = std::ptr::null_mut();
        for name in ["Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI"] {
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            if unsafe {
                GdipCreateFontFamilyFromName(wide.as_ptr(), std::ptr::null_mut(), &mut family)
            } == 0
                && !family.is_null()
            {
                break;
            }
            family = std::ptr::null_mut();
        }
        if family.is_null() {
            return None;
        }
        let mut ptr = std::ptr::null_mut();
        let style = if bold { 1 } else { 0 };
        if unsafe { GdipCreateFont(family, size_px.max(8.0), style, UNIT_PIXEL, &mut ptr) } == 0
            && !ptr.is_null()
        {
            Some(Self { family, ptr })
        } else {
            unsafe { GdipDeleteFontFamily(family) };
            None
        }
    }
}

impl Drop for UiFont {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { GdipDeleteFont(self.ptr) };
        }
        if !self.family.is_null() {
            unsafe { GdipDeleteFontFamily(self.family) };
        }
    }
}

struct StringFormat {
    ptr: *mut c_void,
}

impl StringFormat {
    fn new(center: bool) -> Option<Self> {
        let mut ptr = std::ptr::null_mut();
        let ok = if center {
            unsafe { GdipCreateStringFormat(0, 0, &mut ptr) == 0 }
        } else {
            unsafe { GdipStringFormatGetGenericTypographic(&mut ptr) == 0 }
        };
        if !ok || ptr.is_null() {
            return None;
        }
        if center {
            unsafe {
                GdipSetStringFormatAlign(ptr, 1);
                GdipSetStringFormatLineAlign(ptr, 1);
            }
        }
        Some(Self { ptr })
    }
}

impl Drop for StringFormat {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { GdipDeleteStringFormat(self.ptr) };
        }
    }
}
