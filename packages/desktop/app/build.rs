//! Windows resources for `alloy.exe`, and the libmpv import library the player
//! links. The manifest (per-monitor DPI awareness, Common Controls 6) comes
//! from gpui, which embeds it in every binary that uses it, so this adds none:
//! a second one would collide with it.

use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=../assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("../assets/icon.ico")
        .set("FileDescription", "Alloy")
        .set("ProductName", "Alloy")
        .compile()
        .expect("failed to compile Windows resources");

    link_libmpv();
}

/// libmpv2-sys links `mpv` without saying where it is. scripts/libmpv.mjs
/// stages `mpv.lib` and `libmpv-2.dll`; copied into OUT_DIR, they are on the
/// linker's path, and Cargo puts the DLL on PATH for `cargo run` and
/// `cargo test`.
fn link_libmpv() {
    let staged = Path::new("../resources/mpv");
    println!("cargo:rerun-if-changed={}", staged.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    for name in ["mpv.lib", "libmpv-2.dll"] {
        if let Err(error) = fs::copy(staged.join(name), out.join(name)) {
            println!(
                "cargo:warning=libmpv is not staged ({name}: {error}). Run `node packages/desktop/scripts/prepare-native.mjs`."
            );
            return;
        }
    }
    println!("cargo:rustc-link-search=native={}", out.display());
}
