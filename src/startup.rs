//! Windows logon startup registration compatible with `requireAdministrator` elevation.
//!
//! Windows blocks UAC-elevated executables in `HKCU\...\Run` at logon, so we register a
//! Task Scheduler logon task (`/RL HIGHEST`) via `schtasks.exe` with hidden console window,
//! while cleaning up any legacy Run-key entries.

use std::os::windows::process::CommandExt;
use std::process::Command;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const TASK_NAME: &str = "xPrtSc";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn is_enabled() -> bool {
    let output = Command::new("schtasks.exe")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    if let Ok(out) = output {
        if out.status.success() {
            return true;
        }
    }
    false
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    remove_legacy_run_entries();

    if !enabled {
        let out = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("无法执行 schtasks：{e}"))?;
        if out.status.success() || !is_enabled() {
            return Ok(());
        }
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "取消开机自启任务失败".to_string()
        } else {
            err
        });
    }

    let exe = std::env::current_exe().map_err(|e| format!("无法确定程序路径：{e}"))?;
    let quoted = format!("\"{}\"", exe.display());
    let out = Command::new("schtasks.exe")
        .args([
            "/Create",
            "/TN",
            TASK_NAME,
            "/TR",
            &quoted,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法执行 schtasks：{e}"))?;

    if out.status.success() {
        return Ok(());
    }

    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let detail = if !err.is_empty() { err } else { stdout };
    Err(if detail.is_empty() {
        "创建开机自启计划任务失败（需要管理员权限）".to_string()
    } else {
        detail
    })
}

fn remove_legacy_run_entries() {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(run) = hkcu.open_subkey_with_flags(RUN_SUBKEY, KEY_READ | KEY_WRITE) {
        let _ = run.delete_value("xPrtSc");
        let _ = run.delete_value("Jietu");
    }
}
