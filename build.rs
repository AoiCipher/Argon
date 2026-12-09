fn main() {
    if cfg!(target_os = "macos") {
        // ort's CoreML objects need Apple's clang runtime; link it from the path xcrun reports.
        let output = std::process::Command::new("xcrun")
            .args(["clang", "--print-runtime-dir"])
            .output()
            .expect("xcrun clang must be available on macOS");
        assert!(output.status.success(), "xcrun clang failed");
        let runtime_dir = String::from_utf8(output.stdout).expect("xcrun output must be UTF-8");
        println!("cargo:rustc-link-search=native={}", runtime_dir.trim());
        println!("cargo:rustc-link-lib=clang_rt.osx");
    }
}
