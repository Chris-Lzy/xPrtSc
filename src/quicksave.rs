//! Quick-save directory and timestamped filename helpers for xPrtSc.

use std::path::{Path, PathBuf};

pub const DEFAULT_FOLDER_NAME: &str = "xPrtSc";
pub const FILE_PREFIX: &str = "xPrtSc";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalStamp {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl LocalStamp {
    #[cfg(windows)]
    pub fn now() -> Self {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut st = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        // SAFETY: `st` is a valid mutable stack-allocated SYSTEMTIME.
        unsafe { GetLocalTime(&mut st) };
        Self {
            year: st.wYear,
            month: st.wMonth,
            day: st.wDay,
            hour: st.wHour,
            minute: st.wMinute,
            second: st.wSecond,
        }
    }

    #[cfg(not(windows))]
    pub fn now() -> Self {
        Self {
            year: 2026,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }

    pub fn format_compact(self) -> String {
        format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

pub fn default_pictures_dir() -> PathBuf {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{
            FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
        };
        use windows_sys::Win32::System::Com::CoTaskMemFree;

        let mut raw_ptr: *mut u16 = std::ptr::null_mut();
        // SAFETY: `FOLDERID_Pictures` is a valid KNOWNFOLDERID and `raw_ptr` receives a CoTaskMem buffer.
        let hr = unsafe {
            SHGetKnownFolderPath(
                &FOLDERID_Pictures,
                KF_FLAG_DEFAULT as u32,
                std::ptr::null_mut(),
                &mut raw_ptr,
            )
        };
        if hr == 0 && !raw_ptr.is_null() {
            // SAFETY: `raw_ptr` is NUL-terminated UTF-16 allocated by SHGetKnownFolderPath.
            let len = unsafe {
                let mut n = 0usize;
                while *raw_ptr.add(n) != 0 {
                    n += 1;
                }
                n
            };
            let slice = unsafe { std::slice::from_raw_parts(raw_ptr, len) };
            let path = String::from_utf16_lossy(slice);
            unsafe { CoTaskMemFree(raw_ptr as *const _) };
            if !path.is_empty() {
                return PathBuf::from(path);
            }
        }
    }

    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile).join("Pictures");
        }
    }
    PathBuf::from(".")
}

pub fn resolve_directory(configured: Option<&str>, pictures_dir: &Path) -> PathBuf {
    if let Some(dir) = configured {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    pictures_dir.join(DEFAULT_FOLDER_NAME)
}

pub fn create_file_name<F>(stamp: LocalStamp, extension_without_dot: &str, mut exists: F) -> String
where
    F: FnMut(&str) -> bool,
{
    let cleaned = extension_without_dot.trim().trim_start_matches('.');
    let ext = if cleaned.is_empty() { "png" } else { cleaned };
    let ts = stamp.format_compact();

    let first = format!("{FILE_PREFIX}_{ts}.{ext}");
    if !exists(&first) {
        return first;
    }

    for idx in 1..=99u32 {
        let candidate = format!("{FILE_PREFIX}_{ts}_{idx:02}.{ext}");
        if !exists(&candidate) {
            return candidate;
        }
    }

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{FILE_PREFIX}_{ts}_{nanos:08x}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_directory_is_pictures_xprtsc_folder() {
        let path = resolve_directory(None, Path::new(r"C:\Users\me\Pictures"));
        assert_eq!(path, Path::new(r"C:\Users\me\Pictures").join("xPrtSc"));
    }

    #[test]
    fn configured_directory_wins() {
        let path = resolve_directory(Some("  D:\\shots  "), Path::new(r"C:\Pictures"));
        assert_eq!(path, Path::new(r"D:\shots"));
    }

    #[test]
    fn file_name_uses_local_timestamp() {
        let stamp = LocalStamp {
            year: 2026,
            month: 11,
            day: 22,
            hour: 19,
            minute: 30,
            second: 45,
        };
        let name = create_file_name(stamp, "png", |_| false);
        assert_eq!(name, "xPrtSc_20261122_193045.png");
    }

    #[test]
    fn collision_appends_numeric_suffix() {
        let stamp = LocalStamp {
            year: 2026,
            month: 11,
            day: 22,
            hour: 8,
            minute: 1,
            second: 2,
        };
        let name = create_file_name(stamp, ".jpg", |candidate| {
            candidate == "xPrtSc_20261122_080102.jpg"
        });
        assert_eq!(name, "xPrtSc_20261122_080102_01.jpg");
    }
}
