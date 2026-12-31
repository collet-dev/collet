//! Configures linker symbol visibility and SONAME for `libstride.so`.

use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = match env::var_os("CARGO_MANIFEST_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };
    let map_path = manifest_dir.join("libstride.map");
    println!("cargo:rerun-if-changed={}", map_path.display());

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux" {
        println!(
            "cargo:rustc-cdylib-link-arg=-Wl,--version-script={}",
            map_path.display()
        );
        println!("cargo:rustc-cdylib-link-arg=-Wl,-soname,libstride.so");
        println!("cargo:rustc-cdylib-link-arg=-Wl,--gc-sections");
        if env::var("PROFILE").as_deref() == Ok("release") {
            println!("cargo:rustc-cdylib-link-arg=-Wl,--strip-all");
            // Release builds abort on panic and Bash never unwinds through this library, so
            // the `.eh_frame_hdr` lookup table (about 5.7 KiB of the 512 KiB budget) is dead.
            println!("cargo:rustc-cdylib-link-arg=-Wl,--no-eh-frame-hdr");
        }
    }
}
