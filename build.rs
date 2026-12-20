use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc() -> PathBuf {
    if let Some(rc) = std::env::var_os("RC") {
        return rc.into();
    }
    let bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(bin)
        .expect("Windows SDK not found; set RC to rc.exe")
        .flatten()
        .map(|e| e.path().join(r"x64\rc.exe"))
        .filter(|p| p.exists())
        .collect();
    // Version directories sort lexically in step with their numbers (all 10.0.NNNNN.N).
    dirs.sort();
    dirs.pop().expect("rc.exe not found in Windows SDK; set RC")
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = root.join("windows.manifest");
    println!("cargo:rerun-if-changed=windows.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=res");
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator'");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());

    let res = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("nawi.res");
    let status = Command::new(find_rc())
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg(root.join(r"res\nawi.rc"))
        .status()
        .expect("failed to run rc.exe");
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
