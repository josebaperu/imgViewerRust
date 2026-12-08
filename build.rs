fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() != Some("macos") {
        return;
    }

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    let object = std::path::PathBuf::from(&out_dir).join("open_files.o");
    let archive = std::path::PathBuf::from(&out_dir).join("libimgviewer_open.a");

    let clang = std::process::Command::new("clang")
        .args([
            "-fobjc-arc",
            "-fmodules",
            "-c",
            "macos/open_files.m",
            "-o",
        ])
        .arg(&object)
        .status()
        .expect("clang is required to build the macOS open-document handler");
    assert!(clang.success(), "clang failed to compile macos/open_files.m");

    let archive_status = std::process::Command::new("ar")
        .args(["rcs"])
        .arg(&archive)
        .arg(&object)
        .status()
        .expect("ar");
    assert!(archive_status.success(), "ar failed to archive the open-document handler");

    println!("cargo:rustc-link-search=native={out_dir}");
    println!("cargo:rustc-link-lib=static=imgviewer_open");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rerun-if-changed=macos/open_files.m");
}
