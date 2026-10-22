fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/ssh/file_promise.m")
            .file("src/secrets/device_auth.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("serverhub_file_promise");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=LocalAuthentication");
        println!("cargo:rerun-if-changed=src/secrets/device_auth.m");
        println!("cargo:rerun-if-changed=src/ssh/file_promise.m");
    }
    tauri_build::build();
}
