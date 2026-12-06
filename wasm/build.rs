//! Emit build provenance for the wasm adapter.
//!
//! The contract fingerprint covers declared *shape* only. This string covers
//! build *identity*: source commit, compiler, target triple, and profile. It is
//! surfaced through the `umpire_provenance` / `umpire_provenance_len` exports.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let commit = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let rustc_version = Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".to_string());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".to_string());

    let provenance = format!(
        "commit={} rustc={} target={} profile={}",
        commit, rustc_version, target, profile
    );
    // Cargo env values are single-line; collapse any stray whitespace just in
    // case a toolchain reports something exotic.
    let provenance = provenance.replace(['\n', '\r'], " ");

    println!("cargo:rustc-env=UMPIRE_PROVENANCE={}", provenance);
}
