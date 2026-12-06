fn main() {
    // ONNX Runtime (used for text recognition) checks the macOS version at run time
    // through a helper that lives in clang's runtime library; ask the linker to include it.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-fapple-link-rtlib");
    }
    tauri_build::build()
}
