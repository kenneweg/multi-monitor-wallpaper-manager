use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("stillshift.res");
    // Use the installed Windows SDK without adding a build dependency.
    let base = PathBuf::from(
        env::var_os("ProgramFiles(x86)").expect("Build on Windows with the Windows SDK"),
    )
    .join("Windows Kits/10/bin");
    let mut versions: Vec<_> = std::fs::read_dir(&base)
        .expect("Windows SDK bin directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|p| p.join("x64/rc.exe").is_file())
        .collect();
    versions.sort();
    let rc = versions
        .last()
        .expect("Install Windows SDK Resource Compiler")
        .join("x64/rc.exe");
    let status = Command::new(rc)
        .current_dir("assets")
        .arg("/nologo")
        .arg("/fo")
        .arg(&output)
        .arg("stillshift.rc")
        .status()
        .expect("Run rc.exe");
    assert!(status.success(), "Resource compiler failed");
    println!("cargo:rustc-link-arg-bin=stillshift={}", output.display());
    // The committed application manifest provides Common Controls v6 and PMv2 DPI.
    println!("cargo:rustc-link-arg-bin=stillshift=/MANIFEST:NO");
}
