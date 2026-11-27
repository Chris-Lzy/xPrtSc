//! Shared annotation renderer used by both the live overlay and offscreen export.

use crate::annotation::{AnnotationItem, RectF, RgbColor};
use crate::capture::CapturedFrame;
use crate::gdiplus::{GpPointF, Graphics};
use crate::geometry::{ArrowGeometry, PointD};

pub fn paint_all(
    gfx: &Graphics,
    frame: &CapturedFrame,
    items: &[AnnotationItem],
    offset_x: f64,
    offset_y: f64,
) {
    for item in items {
        paint_item(gfx, frame, item, offset_x, offset_y);
    }
}

pub fn paint_item(
    gfx: &Graphics,
    frame: &CapturedFrame,
    item: &AnnotationItem,
    offset_x: f64,
    offset_y: f64,
) {
    match item {
        AnnotationItem::Rectangle {
            color,
            thickness,
            bounds,
        } => {
            let b = bounds.normalized();
            if b.width >= 1.0 && b.height >= 1.0 {
                draw_stroked_halo(gfx, *color, *thickness as f32, |argb, w| {
                    gfx.draw_rect(
                        argb,
                        w,
                        (b.x + offset_x) as f32,
                        (b.y + offset_y) as f32,
                        b.width as f32,
                        b.height as f32,
                    );
                });
            }
        }
        AnnotationItem::Ellipse {
            color,
            thickness,
            bounds,
        } => {
            let b = bounds.normalized();
            if b.width >= 1.0 && b.height >= 1.0 {
                draw_stroked_halo(gfx, *color, *thickness as f32, |argb, w| {
                    gfx.draw_ellipse(
                        argb,
                        w,
                        (b.x + offset_x) as f32,
                        (b.y + offset_y) as f32,
                        b.width as f32,
                        b.height as f32,
                    );
                });
            }
        }
        AnnotationItem::Arrow {
            color,
            thickness,
            start,
            end,
        } => {
            if start.distance_to(*end) < 2.0 {
                return;
            }
            let head_len = (thickness * 4.0 + 8.0).max(12.0);
            let shortened = ArrowGeometry::shorten(*start, *end, head_len * 0.62);
            let (left, right, tip) = ArrowGeometry::head(*start, *end, head_len);
            draw_stroked_halo(gfx, *color, *thickness as f32, |argb, w| {
                gfx.draw_line(
                    argb,
                    w,
                    (start.x + offset_x) as f32,
                    (start.y + offset_y) as f32,
                    (shortened.x + offset_x) as f32,
                    (shortened.y + offset_y) as f32,
                );
            });
            let pts = [
                GpPointF {
                    x: (tip.x + offset_x) as f32,
                    y: (tip.y + offset_y) as f32,
                },
                GpPointF {
                    x: (left.x + offset_x) as f32,
                    y: (left.y + offset_y) as f32,
                },
                GpPointF {
                    x: (right.x + offset_x) as f32,
                    y: (right.y + offset_y) as f32,
                },
            ];
            if color.is_light() {
                gfx.fill_polygon(0x9600_0000, &pts);
            }
            gfx.fill_polygon(color.argb(255), &pts);
        }
        AnnotationItem::Pen {
            color,
            thickness,
            points,
        } => {
            if points.len() < 2 {
                return;
            }
            let pts: Vec<GpPointF> = points
                .iter()
                .map(|p| GpPointF {
                    x: (p.x + offset_x) as f32,
                    y: (p.y + offset_y) as f32,
                })
                .collect();
            draw_stroked_halo(gfx, *color, *thickness as f32, |argb, w| {
                gfx.draw_lines(argb, w, &pts);
            });
        }
        AnnotationItem::Mosaic { bounds, block_size } => {
            paint_mosaic(gfx, frame, *bounds, *block_size, offset_x, offset_y);
        }
        AnnotationItem::Text {
            color,
            origin,
            text,
            font_size,
        } => {
            if text.trim().is_empty() {
                return;
            }
            let x = (origin.x + offset_x) as f32;
            let y = (origin.y + offset_y) as f32;
            let size = (*font_size as f32).max(8.0);
            if color.is_light() {
                gfx.draw_text(
                    text,
                    size,
                    false,
                    0xAA00_0000,
                    x + 1.0,
                    y + 1.0,
                    4000.0,
                    1000.0,
                    false,
                );
            }
            gfx.draw_text(
                text,
                size,
                false,
                color.argb(255),
                x,
                y,
                4000.0,
                1000.0,
                false,
            );
        }
    }
}

fn draw_stroked_halo<F>(_gfx: &Graphics, color: RgbColor, thickness: f32, mut draw: F)
where
    F: FnMut(u32, f32),
{
    let t = thickness.max(1.0);
    if color.is_light() {
        draw(0x9600_0000, t + 2.0);
    }
    draw(color.argb(255), t);
}

fn paint_mosaic(
    gfx: &Graphics,
    frame: &CapturedFrame,
    bounds: RectF,
    block_size: i32,
    offset_x: f64,
    offset_y: f64,
) {
    let b = bounds.normalized();
    if b.width < 2.0 || b.height < 2.0 {
        return;
    }

    let rx = (b.x.floor() as i32).clamp(0, frame.width);
    let ry = (b.y.floor() as i32).clamp(0, frame.height);
    let r_right = ((b.x + b.width).ceil() as i32).clamp(0, frame.width);
    let r_bottom = ((b.y + b.height).ceil() as i32).clamp(0, frame.height);
    let rw = r_right - rx;
    let rh = r_bottom - ry;
    if rw <= 1 || rh <= 1 {
        return;
    }

    let block = block_size.max(2);
    let stride = (frame.width as usize) * 4;

    let mut y = 0;
    while y < rh {
        let bh = block.min(rh - y);
        let mut x = 0;
        while x < rw {
            let bw = block.min(rw - x);
            let mut sum_b = 0u64;
            let mut sum_g = 0u64;
            let mut sum_r = 0u64;
            let mut count = 0u64;
            for yy in 0..bh {
                let row = ((ry + y + yy) as usize) * stride;
                for xx in 0..bw {
                    let idx = row + ((rx + x + xx) as usize) * 4;
                    sum_b += u64::from(frame.bgra[idx]);
                    sum_g += u64::from(frame.bgra[idx + 1]);
                    sum_r += u64::from(frame.bgra[idx + 2]);
                    count += 1;
                }
            }
            if count > 0 {
                let avg = RgbColor::new(
                    (sum_r / count) as u8,
                    (sum_g / count) as u8,
                    (sum_b / count) as u8,
                );
                gfx.fill_rect(
                    avg.argb(255),
                    ((rx + x) as f64 + offset_x) as f32,
                    ((ry + y) as f64 + offset_y) as f32,
                    bw as f32,
                    bh as f32,
                );
            }
            x += block;
        }
        y += block;
    }
}

#[allow(dead_code)]
fn _keep_point_import(_: PointD) {}
