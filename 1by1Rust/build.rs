//! Embeds assets/app.ico (copied from 1by1Player/app.ico) as the Windows executable icon.
//! Uses the Windows SDK resource compiler (rc.exe); no extra crate is needed.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = manifest.join("assets").join("app.ico");
    let rc_file = out_dir.join("app-icon.rc");
    let res_file = out_dir.join("app-icon.res");

    // Resource id 1: the shell and Explorer use the lowest-numbered icon group as the exe icon.
    let ico_rc = ico.display().to_string().replace('\\', "\\\\");
    std::fs::write(&rc_file, format!("1 ICON \"{ico_rc}\"\r\n")).expect("write app-icon.rc");

    let rc = find_rc().expect("rc.exe (Windows SDK) not found; cannot embed the exe icon");
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .expect("run rc.exe");
    assert!(status.success(), "rc.exe failed to compile the icon resource");
    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}

fn find_rc() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RC") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let c = dir.join("rc.exe");
            if c.is_file() {
                return Some(c);
            }
        }
    }
    // Windows Kits: <Program Files (x86)>\Windows Kits\10\bin\<version>\<arch>\rc.exe
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };
    let mut roots = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(p) = std::env::var_os(var) {
            roots.push(PathBuf::from(p).join("Windows Kits").join("10").join("bin"));
        }
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for e in entries.flatten() {
            let c = e.path().join(arch).join("rc.exe");
            if c.is_file() {
                found.push(c);
            }
        }
        // older SDK layout: bin\rc.exe
        let flat = root.join("rc.exe");
        if flat.is_file() {
            found.push(flat);
        }
    }
    found.sort();
    let _ = Path::new(".");
    found.pop() // highest SDK version
}
