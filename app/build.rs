//! Embeds the program icon and version resource (see assets/icon_res.rs) and
//! stages Rustolonia's shared .NET host next to `jiffshot.exe` when it is used
//! (not with the `rust-core` feature alone, which links the pure-Rust host in).

#[cfg(windows)]
include!("../assets/icon_res.rs");

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=../assets/icon_res.rs");
    #[cfg(windows)]
    embed_icon("../assets/jiffshot.ico");
    let rust_core = std::env::var_os("CARGO_FEATURE_RUST_CORE").is_some();
    let dotnet_core = std::env::var_os("CARGO_FEATURE_DOTNET_CORE").is_some();
    if rust_core && !dotnet_core {
        // Only the pure-Rust host is linked in: there is no host library to stage.
    } else if std::env::var_os("CARGO_FEATURE_STATIC_HOST").is_some() {
        link_linux_system_fontconfig();
    } else {
        copy_host();
    }
}

/// Prefer the system `libfontconfig.so.1` over Rustolonia's statically bundled
/// Ubuntu 22.04 `libfontconfig.a` (2.13.1), which cannot parse newer system
/// configs such as fontconfig 2.18 `xsi:nil` attributes. Paired with the
/// direct `FcGetVersion` call in `app/src/linux/main.rs`, this resolves
/// `libskia.a`'s fontconfig symbols dynamically under both `lld` and `ld.bfd`.
fn link_linux_system_fontconfig() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS");
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV");
    if target_os.as_deref() == Ok("linux") && target_env.as_deref() != Ok("musl") {
        println!("cargo:rustc-link-lib=dylib:+verbatim=libfontconfig.so.1");
        // Keep Skia's bundled FreeType symbols private so system
        // `libfontconfig.so.1` resolves all `FT_*` calls against the system
        // `libfreetype.so.6` instead of mixing ABIs via `.dynsym` interposition.
        println!("cargo:rustc-link-arg=-Wl,--exclude-libs,libskia.a:libfreetype.a");
    }
}

/// Copies the host directory `rustolonia-sys` staged (its native libraries)
/// into the profile directory the executable is linked into.
fn copy_host() {
    let Some(host) = std::env::var_os("DEP_RUSTOLONIA_HOST_HOST_DIR").map(PathBuf::from) else {
        println!(
            "cargo:warning=no Rustolonia host was staged; copy it next to jiffshot.exe yourself"
        );
        return;
    };
    // OUT_DIR is <target>/<profile>/build/jiffshot-<hash>/out, or
    // <target>/<profile>/build/jiffshot/<hash>/out in newer Cargo layouts.
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let Some(profile) = out
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(std::path::Path::parent)
    else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&host) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dll") || e == "so" || e == "dylib")
        {
            println!("cargo:rerun-if-changed={}", path.display());
            if let Err(error) = std::fs::copy(&path, profile.join(entry.file_name())) {
                println!("cargo:warning=copying {}: {error}", path.display());
            }
        }
    }
    println!("cargo:rerun-if-env-changed=RUSTOLONIA_HOST_DIR");
}
