//! Annotation model, palette, thickness presets, and undo/redo history.

use crate::geometry::PointD;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationTool {
    Select,
    Rectangle,
    Ellipse,
    Arrow,
    Pen,
    Mosaic,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn argb(self, alpha: u8) -> u32 {
        ((alpha as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub const fn colorref(self) -> u32 {
        ((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32)
    }

    pub fn is_light(self) -> bool {
        f64::from(self.r) * 0.3 + f64::from(self.g) * 0.59 + f64::from(self.b) * 0.11 > 200.0
    }
}

pub const PALETTE: &[(RgbColor, &str)] = &[
    (RgbColor::new(0xE5, 0x45, 0x45), "红"),
    (RgbColor::new(0xF0, 0x8A, 0x1A), "橙"),
    (RgbColor::new(0xEA, 0xB3, 0x08), "黄"),
    (RgbColor::new(0x16, 0xA3, 0x4A), "绿"),
    (RgbColor::new(0x25, 0x63, 0xEB), "蓝"),
    (RgbColor::new(0x93, 0x33, 0xEA), "紫"),
    (RgbColor::new(0x11, 0x11, 0x11), "黑"),
    (RgbColor::new(0xFF, 0xFF, 0xFF), "白"),
];

pub const THICKNESS_OPTIONS: &[(f64, &str)] = &[(2.0, "细"), (4.0, "中"), (8.0, "粗")];

pub fn thickness_name(thickness: f64) -> &'static str {
    if thickness >= 7.0 {
        "粗"
    } else if thickness >= 3.5 {
        "中"
    } else {
        "细"
    }
}

pub fn mosaic_block_size(thickness: f64) -> i32 {
    if thickness >= 7.0 {
        20
    } else if thickness >= 3.5 {
        12
    } else {
        6
    }
}

pub fn font_size_for_thickness(thickness: f64) -> f64 {
    if thickness >= 7.0 {
        36.0
    } else if thickness >= 3.5 {
        24.0
    } else {
        16.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectF {
    pub fn from_points(a: PointD, b: PointD) -> Self {
        Self {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            width: (a.x - b.x).abs(),
            height: (a.y - b.y).abs(),
        }
    }

    pub fn normalized(self) -> Self {
        Self {
            x: self.x.min(self.x + self.width),
            y: self.y.min(self.y + self.height),
            width: self.width.abs(),
            height: self.height.abs(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum AnnotationItem {
    Rectangle {
        color: RgbColor,
        thickness: f64,
        bounds: RectF,
    },
    Ellipse {
        color: RgbColor,
        thickness: f64,
        bounds: RectF,
    },
    Arrow {
        color: RgbColor,
        thickness: f64,
        start: PointD,
        end: PointD,
    },
    Pen {
        color: RgbColor,
        thickness: f64,
        points: Vec<PointD>,
    },
    Mosaic {
        bounds: RectF,
        block_size: i32,
    },
    Text {
        color: RgbColor,
        origin: PointD,
        text: String,
        font_size: f64,
    },
}

impl AnnotationItem {
    pub fn is_worth_keeping(&self) -> bool {
        match self {
            Self::Rectangle { bounds, .. } | Self::Ellipse { bounds, .. } => {
                bounds.width >= 2.0 && bounds.height >= 2.0
            }
            Self::Mosaic { bounds, .. } => bounds.width >= 2.0 && bounds.height >= 2.0,
            Self::Arrow { start, end, .. } => start.distance_to(*end) >= 4.0,
            Self::Pen { points, .. } => points.len() >= 2,
            Self::Text { text, .. } => !text.trim().is_empty(),
        }
    }
}

const MAX_HISTORY_DEPTH: usize = 40;

#[derive(Debug, Default)]
pub struct AnnotationHistory {
    items: Vec<AnnotationItem>,
    undo: Vec<Vec<AnnotationItem>>,
    redo: Vec<Vec<AnnotationItem>>,
}

impl AnnotationHistory {
    pub fn items(&self) -> &[AnnotationItem] {
        &self.items
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn has_items(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn add(&mut self, item: AnnotationItem) {
        self.push_undo();
        self.items.push(item);
        self.redo.clear();
    }

    pub fn clear(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.push_undo();
        self.items.clear();
        self.redo.clear();
    }

    pub fn reset(&mut self) {
        self.items.clear();
        self.undo.clear();
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(self.items.clone());
            self.items = prev;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.items.clone());
            self.items = next;
        }
    }

    fn push_undo(&mut self) {
        self.undo.push(self.items.clone());
        self.redo.clear();
        if self.undo.len() > MAX_HISTORY_DEPTH {
            let excess = self.undo.len() - MAX_HISTORY_DEPTH;
            self.undo.drain(0..excess);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_undo_redo_and_clear_work_with_depth_cap() {
        let mut h = AnnotationHistory::default();
        for i in 0..45 {
            h.add(AnnotationItem::Rectangle {
                color: PALETTE[0].0,
                thickness: 4.0,
                bounds: RectF {
                    x: i as f64,
                    y: 0.0,
                    width: 20.0,
                    height: 20.0,
                },
            });
        }
        assert_eq!(h.items().len(), 45);
        assert!(h.can_undo());
        h.clear();
        assert!(!h.has_items());
        h.undo();
        assert_eq!(h.items().len(), 45);
        h.redo();
        assert!(!h.has_items());
    }
}
