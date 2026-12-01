use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=manifests/netprofile.manifest");
    println!("cargo:rerun-if-changed=manifests/netprofile-apply.manifest");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let ui_manifest = manifest_dir.join("manifests").join("netprofile.manifest");
    let apply_manifest = manifest_dir
        .join("manifests")
        .join("netprofile-apply.manifest");

    println!("cargo:rustc-link-arg-bin=netprofile=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=netprofile=/MANIFESTUAC:NO");
    println!(
        "cargo:rustc-link-arg-bin=netprofile=/MANIFESTINPUT:{}",
        ui_manifest.display()
    );
    println!("cargo:rustc-link-arg-bin=netprofile-apply=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=netprofile-apply=/MANIFESTUAC:NO");
    println!(
        "cargo:rustc-link-arg-bin=netprofile-apply=/MANIFESTINPUT:{}",
        apply_manifest.display()
    );
}
