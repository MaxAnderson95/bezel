//! Links Sparkle.framework into the macOS build, from the copy `scripts/sparkle.sh` downloads.
//! The first rpath finds the copy embedded in Bezel.app; the second finds the downloaded one,
//! for `cargo run` and the tests, and `scripts/bundle.sh` removes it from Bezel.app.

use std::path::Path;
use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR");
    let script = Path::new(&manifest).join("../../scripts/sparkle.sh");
    let output = Command::new("sh")
        .arg(&script)
        .output()
        .unwrap_or_else(|e| panic!("couldn't run {}: {e}", script.display()));
    if !output.status.success() {
        panic!(
            "{} failed:\n{}",
            script.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let folder = String::from_utf8(output.stdout).expect("a UTF-8 path");
    let folder = folder.trim();
    println!("cargo:rerun-if-changed={}", script.display());
    println!("cargo:rerun-if-changed={folder}/Sparkle.framework/Versions/B/Sparkle");
    println!("cargo:rustc-link-search=framework={folder}");
    println!("cargo:rustc-link-lib=framework=Sparkle");
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{folder}");
}
