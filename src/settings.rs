//! Application settings persistence (`%AppData%\xPrtSc\settings.json`).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub ocr_base_url: String,
    pub ocr_timeout_seconds: i32,
    pub quick_save_directory: String,
    pub run_at_startup: bool,
    pub jpeg_quality: i32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ocr_base_url: String::new(),
            ocr_timeout_seconds: 15,
            quick_save_directory: String::new(),
            run_at_startup: false,
            jpeg_quality: 90,
        }
    }
}

impl AppSettings {
    pub fn normalize(&mut self) {
        self.ocr_base_url = self.ocr_base_url.trim().to_string();
        self.quick_save_directory = self.quick_save_directory.trim().to_string();
        self.ocr_timeout_seconds = self.ocr_timeout_seconds.clamp(1, 120);
        self.jpeg_quality = self.jpeg_quality.clamp(50, 100);
    }
}

pub fn default_settings_path() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(appdata).join("xPrtSc").join("settings.json")
}

fn legacy_jietu_settings_path() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(appdata).join("Jietu").join("settings.json")
}

pub fn load_from(path: Option<&Path>) -> AppSettings {
    let target = path.map(PathBuf::from).unwrap_or_else(default_settings_path);
    let effective = if path.is_none() && !target.exists() {
        let legacy = legacy_jietu_settings_path();
        if legacy.exists() {
            legacy
        } else {
            target
        }
    } else {
        target
    };

    let Ok(raw) = fs::read_to_string(&effective) else {
        return AppSettings::default();
    };
    let mut parsed: AppSettings = serde_json::from_str(&raw).unwrap_or_default();
    parsed.normalize();
    parsed
}

pub fn save_to(settings: &AppSettings, path: Option<&Path>) -> Result<(), String> {
    let mut normalized = settings.clone();
    normalized.normalize();
    let target = path.map(PathBuf::from).unwrap_or_else(default_settings_path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建设置目录：{e}"))?;
        }
    }
    let json =
        serde_json::to_string_pretty(&normalized).map_err(|e| format!("序列化设置失败：{e}"))?;
    fs::write(&target, json).map_err(|e| format!("写入设置失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_fields_and_clamps_quality() {
        let dir = std::env::temp_dir().join(format!("xprtsc-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");

        let settings = AppSettings {
            ocr_base_url: " http://127.0.0.1:18765/ ".to_string(),
            ocr_timeout_seconds: 20,
            quick_save_directory: r"D:\截图".to_string(),
            run_at_startup: true,
            jpeg_quality: 5,
        };
        save_to(&settings, Some(&path)).expect("save should succeed");
        let loaded = load_from(Some(&path));
        assert_eq!(loaded.ocr_base_url, "http://127.0.0.1:18765/");
        assert_eq!(loaded.ocr_timeout_seconds, 20);
        assert_eq!(loaded.quick_save_directory, r"D:\截图");
        assert!(loaded.run_at_startup);
        assert_eq!(loaded.jpeg_quality, 50);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_returns_defaults() {
        let path = std::env::temp_dir().join("xprtsc-nonexistent-999999.json");
        let loaded = load_from(Some(&path));
        assert_eq!(loaded.ocr_base_url, "");
        assert_eq!(loaded.jpeg_quality, 90);
        assert_eq!(loaded.ocr_timeout_seconds, 15);
        assert!(!loaded.run_at_startup);
    }
}
