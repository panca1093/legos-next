// The prebuilt ONNX Runtime references __isPlatformVersionAtLeast, which only clang's runtime provides; release links fail without it.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
        && let Ok(out) = std::process::Command::new("clang")
            .arg("-print-file-name=libclang_rt.osx.a")
            .output()
    {
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if std::path::Path::new(&path).is_file() {
            println!("cargo:rustc-link-arg={path}");
        }
    }
}
