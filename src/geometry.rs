//! Selection and annotation geometry primitives in screenshot pixel space.

use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointD {
    pub x: f64,
    pub y: f64,
}

impl PointD {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance_to(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    None,
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

/// Selection rectangle in virtual-screen physical pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PixelRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x <= f64::from(self.right())
            && y <= f64::from(self.bottom())
    }

    pub const fn is_large_enough(self, minimum: i32) -> bool {
        self.width >= minimum && self.height >= minimum
    }

    pub fn normalize(
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        bound_width: i32,
        bound_height: i32,
    ) -> Self {
        let left = (x0.min(x1).floor() as i32).clamp(0, bound_width);
        let top = (y0.min(y1).floor() as i32).clamp(0, bound_height);
        let right = (x0.max(x1).ceil() as i32).clamp(0, bound_width);
        let bottom = (y0.max(y1).ceil() as i32).clamp(0, bound_height);
        Self::new(left, top, (right - left).max(0), (bottom - top).max(0))
    }

    pub fn constrain_square(x0: f64, y0: f64, x1: f64, y1: f64) -> (f64, f64) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let side = dx.abs().max(dy.abs());
        let sx = if dx < 0.0 { -1.0 } else { 1.0 };
        let sy = if dy < 0.0 { -1.0 } else { 1.0 };
        (x0 + sx * side, y0 + sy * side)
    }

    pub fn snap_angle(start: PointD, current: PointD) -> PointD {
        let dx = current.x - start.x;
        let dy = current.y - start.y;
        let angle = dy.atan2(dx);
        let step = PI / 4.0;
        let snapped = (angle / step).round() * step;
        let length = (dx * dx + dy * dy).sqrt();
        PointD::new(
            start.x + snapped.cos() * length,
            start.y + snapped.sin() * length,
        )
    }

    pub fn move_by(self, dx: i32, dy: i32, bound_width: i32, bound_height: i32) -> Self {
        let max_x = (bound_width - self.width).max(0);
        let max_y = (bound_height - self.height).max(0);
        let x = (self.x + dx).clamp(0, max_x);
        let y = (self.y + dy).clamp(0, max_y);
        Self::new(x, y, self.width, self.height)
    }

    pub fn resize(
        self,
        handle: ResizeHandle,
        dx: i32,
        dy: i32,
        bound_width: i32,
        bound_height: i32,
        minimum: i32,
    ) -> Self {
        if handle == ResizeHandle::None {
            return self;
        }

        let mut left = self.x;
        let mut top = self.y;
        let mut right = self.right();
        let mut bottom = self.bottom();

        if matches!(
            handle,
            ResizeHandle::North | ResizeHandle::NorthEast | ResizeHandle::NorthWest
        ) {
            top += dy;
        }
        if matches!(
            handle,
            ResizeHandle::South | ResizeHandle::SouthEast | ResizeHandle::SouthWest
        ) {
            bottom += dy;
        }
        if matches!(
            handle,
            ResizeHandle::West | ResizeHandle::NorthWest | ResizeHandle::SouthWest
        ) {
            left += dx;
        }
        if matches!(
            handle,
            ResizeHandle::East | ResizeHandle::NorthEast | ResizeHandle::SouthEast
        ) {
            right += dx;
        }

        if right - left < minimum {
            if matches!(
                handle,
                ResizeHandle::West | ResizeHandle::NorthWest | ResizeHandle::SouthWest
            ) {
                left = right - minimum;
            } else {
                right = left + minimum;
            }
        }

        if bottom - top < minimum {
            if matches!(
                handle,
                ResizeHandle::North | ResizeHandle::NorthEast | ResizeHandle::NorthWest
            ) {
                top = bottom - minimum;
            } else {
                bottom = top + minimum;
            }
        }

        left = left.clamp(0, bound_width);
        top = top.clamp(0, bound_height);
        right = right.clamp(0, bound_width);
        bottom = bottom.clamp(0, bound_height);

        if right - left < minimum || bottom - top < minimum {
            return self;
        }

        Self::new(left, top, right - left, bottom - top)
    }
}

pub struct ArrowGeometry;

impl ArrowGeometry {
    /// Returns `(left_wing, right_wing, tip)` for an arrow head with wing length `length`.
    pub fn head(start: PointD, end: PointD, length: f64) -> (PointD, PointD, PointD) {
        let angle = (end.y - start.y).atan2(end.x - start.x);
        const SPREAD: f64 = PI / 7.0;
        let left = PointD::new(
            end.x - length * (angle - SPREAD).cos(),
            end.y - length * (angle - SPREAD).sin(),
        );
        let right = PointD::new(
            end.x - length * (angle + SPREAD).cos(),
            end.y - length * (angle + SPREAD).sin(),
        );
        (left, right, end)
    }

    /// Pulls back the shaft endpoint so the stroke does not poke past the arrowhead tip.
    pub fn shorten(start: PointD, end: PointD, distance: f64) -> PointD {
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.001 || distance <= 0.0 {
            return end;
        }
        if distance >= len {
            return start;
        }
        let t = (len - distance) / len;
        PointD::new(start.x + dx * t, start.y + dy * t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_handles_reverse_drag_and_clamps() {
        let rect = PixelRect::normalize(80.0, 60.0, 10.0, -5.0, 100, 50);
        assert_eq!(rect, PixelRect::new(10, 0, 70, 50));
    }

    #[test]
    fn move_stays_inside_the_image() {
        let rect = PixelRect::new(10, 10, 40, 20);
        let moved = rect.move_by(-100, 1000, 100, 80);
        assert_eq!(moved, PixelRect::new(0, 60, 40, 20));
    }

    #[test]
    fn resize_keeps_minimum_size() {
        let rect = PixelRect::new(20, 20, 40, 30);
        let shrunk = rect.resize(ResizeHandle::West, 100, 0, 200, 200, 8);
        assert_eq!(shrunk.width, 8);
        assert_eq!(shrunk.right(), rect.right());
    }

    #[test]
    fn contains_includes_edges() {
        let rect = PixelRect::new(5, 5, 10, 10);
        assert!(rect.contains(5.0, 5.0));
        assert!(rect.contains(15.0, 15.0));
        assert!(!rect.contains(4.0, 5.0));
        assert!(!rect.contains(16.0, 10.0));
    }

    #[test]
    fn square_constraint_uses_longer_side() {
        let (x, y) = PixelRect::constrain_square(0.0, 0.0, 10.0, -4.0);
        assert_eq!(x, 10.0);
        assert_eq!(y, -10.0);
    }

    #[test]
    fn arrow_head_tip_is_end_point() {
        let start = PointD::new(0.0, 0.0);
        let end = PointD::new(30.0, 0.0);
        let (left, right, tip) = ArrowGeometry::head(start, end, 12.0);
        assert_eq!(tip, end);
        assert!(left.y < 0.0 || right.y < 0.0);
        assert!(left.y > 0.0 || right.y > 0.0);
        assert!(left.x < end.x);
    }

    #[test]
    fn arrow_shorten_moves_end_toward_start() {
        let start = PointD::new(0.0, 0.0);
        let end = PointD::new(10.0, 0.0);
        let shortened = ArrowGeometry::shorten(start, end, 4.0);
        assert!((shortened.x - 6.0).abs() < 1e-3);
        assert!(shortened.y.abs() < 1e-3);
        assert_eq!(ArrowGeometry::shorten(start, end, 0.0), end);
    }
}
