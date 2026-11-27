//! Image composition, PNG/JPEG encoding, file saving, and DIB formatting.

use crate::annotation::AnnotationItem;
use crate::capture::CapturedFrame;
use crate::gdiplus::{Graphics, ScanBitmap};
use crate::geometry::PixelRect;
use crate::painter;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ColorType, ImageEncoder};
use std::fs;
use std::path::Path;

pub struct ComposedImage {
    pub width: u32,
    pub height: u32,
    /// Top-down BGRA bytes (`width * height * 4`), alpha = 255.
    pub bgra: Vec<u8>,
}

pub fn compose(
    frame: &CapturedFrame,
    selection: PixelRect,
    items: &[AnnotationItem],
) -> Result<ComposedImage, String> {
    if selection.width <= 0 || selection.height <= 0 {
        return Err("选区无效".to_string());
    }
    if selection.x < 0
        || selection.y < 0
        || selection.right() > frame.width
        || selection.bottom() > frame.height
    {
        return Err("选区超出画面".to_string());
    }

    let w = selection.width as usize;
    let h = selection.height as usize;
    let src_stride = (frame.width as usize) * 4;
    let dst_stride = w * 4;
    let mut bgra = vec![0u8; dst_stride * h];

    for row in 0..h {
        let src_off = ((selection.y as usize) + row) * src_stride + (selection.x as usize) * 4;
        let dst_off = row * dst_stride;
        bgra[dst_off..dst_off + dst_stride]
            .copy_from_slice(&frame.bgra[src_off..src_off + dst_stride]);
    }

    if !items.is_empty() {
        // SAFETY: `bgra` lives until after `gfx` and `bmp` are dropped before returning `bgra`.
        let bmp = unsafe { ScanBitmap::from_bgra_mut(selection.width, selection.height, &mut bgra) }
            .ok_or_else(|| "无法创建导出画布".to_string())?;
        let gfx = Graphics::from_bitmap(&bmp).ok_or_else(|| "无法创建导出绘图上下文".to_string())?;
        gfx.set_clip_rect(0.0, 0.0, selection.width as f32, selection.height as f32);
        painter::paint_all(
            &gfx,
            frame,
            items,
            f64::from(-selection.x),
            f64::from(-selection.y),
        );
        gfx.reset_clip();
        drop(gfx);
        drop(bmp);
    }

    // Ensure opaque alpha across the exported image.
    for px in bgra.chunks_exact_mut(4) {
        px[3] = 255;
    }

    Ok(ComposedImage {
        width: selection.width as u32,
        height: selection.height as u32,
        bgra,
    })
}

pub fn encode_png(image: &ComposedImage) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity(image.bgra.len());
    for px in image.bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    let mut out = Vec::new();
    let encoder = PngEncoder::new(&mut out);
    encoder
        .write_image(&rgba, image.width, image.height, ColorType::Rgba8.into())
        .map_err(|e| format!("PNG 编码失败：{e}"))?;
    Ok(out)
}

pub fn encode_jpeg(image: &ComposedImage, quality: i32) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity((image.width as usize) * (image.height as usize) * 3);
    for px in image.bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[px[2], px[1], px[0]]);
    }
    let mut out = Vec::new();
    let q = quality.clamp(50, 100) as u8;
    let encoder = JpegEncoder::new_with_quality(&mut out, q);
    encoder
        .write_image(&rgb, image.width, image.height, ColorType::Rgb8.into())
        .map_err(|e| format!("JPEG 编码失败：{e}"))?;
    Ok(out)
}

pub fn save_to_file(
    image: &ComposedImage,
    path: &Path,
    jpeg_quality: i32,
) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let bytes = if ext == "jpg" || ext == "jpeg" {
        encode_jpeg(image, jpeg_quality)?
    } else {
        encode_png(image)?
    };

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建保存目录：{e}"))?;
        }
    }
    fs::write(path, bytes).map_err(|e| format!("写入文件失败：{e}"))
}

/// Builds a Windows CF_DIB payload (40-byte BITMAPINFOHEADER + bottom-up 32bpp BGRA pixels).
pub fn build_cf_dib(image: &ComposedImage) -> Vec<u8> {
    let w = image.width as i32;
    let h = image.height as i32;
    let stride = (image.width as usize) * 4;
    let image_size = stride * (image.height as usize);
    let mut dib = Vec::with_capacity(40 + image_size);

    // BITMAPINFOHEADER (40 bytes, little-endian)
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&w.to_le_bytes()); // biWidth
    dib.extend_from_slice(&h.to_le_bytes()); // biHeight (>0 = bottom-up)
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    dib.extend_from_slice(&(image_size as u32).to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    dib.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    dib.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    dib.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    for row in (0..image.height as usize).rev() {
        let start = row * stride;
        dib.extend_from_slice(&image.bgra[start..start + stride]);
    }
    dib
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::PALETTE;
    use crate::gdiplus::GdiplusGuard;

    #[test]
    fn dib_header_and_bottom_up_row_order_are_valid() {
        let img = ComposedImage {
            width: 2,
            height: 2,
            // Row 0 (top): red, green; Row 1 (bottom): blue, white (BGRA)
            bgra: vec![
                0, 0, 255, 255, 0, 255, 0, 255, // top
                255, 0, 0, 255, 255, 255, 255, 255, // bottom
            ],
        };
        let dib = build_cf_dib(&img);
        assert_eq!(dib.len(), 40 + 16);
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 32);
        // Bottom row appears first in bottom-up DIB
        assert_eq!(&dib[40..44], &[255, 0, 0, 255]);
        assert_eq!(&dib[48..52], &[0, 0, 255, 255]);
    }

    #[test]
    fn compose_and_encode_png_and_jpeg_roundtrip() {
        let _gdip = GdiplusGuard::startup().expect("gdiplus startup");
        let frame = CapturedFrame {
            origin_x: 0,
            origin_y: 0,
            width: 16,
            height: 16,
            monitor_count: 1,
            bgra: vec![200; 16 * 16 * 4],
        };
        let items = vec![AnnotationItem::Rectangle {
            color: PALETTE[0].0,
            thickness: 2.0,
            bounds: crate::annotation::RectF {
                x: 2.0,
                y: 2.0,
                width: 8.0,
                height: 8.0,
            },
        }];
        let composed = compose(&frame, PixelRect::new(1, 1, 12, 10), &items).unwrap();
        assert_eq!(composed.width, 12);
        assert_eq!(composed.height, 10);

        let png = encode_png(&composed).unwrap();
        let decoded_png = image::load_from_memory(&png).unwrap();
        assert_eq!(decoded_png.width(), 12);
        assert_eq!(decoded_png.height(), 10);

        let jpg = encode_jpeg(&composed, 90).unwrap();
        let decoded_jpg = image::load_from_memory(&jpg).unwrap();
        assert_eq!(decoded_jpg.width(), 12);
        assert_eq!(decoded_jpg.height(), 10);
    }
}
