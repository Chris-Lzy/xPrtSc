pub mod annotation;
pub mod geometry;
pub mod ocr;
pub mod quicksave;
pub mod settings;
pub mod wechat;

#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod export;
#[cfg(windows)]
pub mod gdiplus;
#[cfg(windows)]
pub mod ocr_ui;
#[cfg(windows)]
pub mod overlay;
#[cfg(windows)]
pub mod painter;
#[cfg(windows)]
pub mod settings_ui;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod wechat_watch;
#[cfg(windows)]
pub mod win_util;
