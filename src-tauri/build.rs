fn main() {
    // The host uses only std. Build it alongside the Windows app so cargo,
    // tauri dev, and the installer always use the same target architecture.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for file in ["main.rs", "wire.rs", "io.bunni.json"] {
            println!("cargo:rerun-if-changed=host/{file}");
        }
        let mut rustc = std::process::Command::new(std::env::var_os("RUSTC").unwrap());
        if let Ok(linker) = std::env::var("RUSTC_LINKER") {
            rustc.arg(format!("-Clinker={linker}"));
        }
        if let Ok(flags) = std::env::var("CARGO_ENCODED_RUSTFLAGS") {
            rustc.args(flags.split('\x1f').filter(|arg| !arg.is_empty()));
        }
        let status = rustc
            .args([
                "--edition=2024",
                "--target",
                &std::env::var("TARGET").unwrap(),
                "-C",
                "opt-level=s",
                "-C",
                "strip=symbols",
                "-C",
                "target-feature=+crt-static",
                "host/main.rs",
                "-o",
                "host/bunni-host.exe",
            ])
            .status()
            .expect("build native messaging host");
        assert!(status.success());
    }
    tauri_build::build()
}
