use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/app.ico");

    let target = env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let manifest = Path::new(&manifest_dir).join("app.manifest");
    let icon = Path::new(&manifest_dir).join("assets").join("app.ico");
    let out_dir = env::var("OUT_DIR").unwrap_or_default();
    let out_path = Path::new(&out_dir);

    let mut rc_content = String::new();
    if manifest.exists() {
        let manifest_str = manifest.to_string_lossy().replace('\\', "/");
        rc_content.push_str(&format!("1 24 \"{manifest_str}\"\n"));
    } else {
        println!("cargo:warning=app.manifest missing; skipping manifest embedding");
    }

    if icon.exists() {
        let icon_str = icon.to_string_lossy().replace('\\', "/");
        rc_content.push_str(&format!("1 ICON \"{icon_str}\"\n"));
    }

    if rc_content.is_empty() {
        return;
    }

    let rc_path = out_path.join("app.rc");
    if fs::write(&rc_path, rc_content).is_err() {
        println!("cargo:warning=failed to write OUT_DIR/app.rc");
        return;
    }

    let res_path = out_path.join("app.res");
    let status = Command::new("windres")
        .arg(rc_path.to_str().unwrap())
        .args(["-O", "coff", "-o"])
        .arg(res_path.to_str().unwrap())
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(s) => {
            panic!("windres failed with exit code {:?}", s.code());
        }
        Err(e) => {
            panic!("failed to execute windres: {e}");
        }
    }
}
