//! Builds the Rattle crate with cargo-rattle, and generates runtime
//! checks from the same source with rattle-boundary.

use std::env;
use std::process::Command;

fn main() {
    let out_dir = format!("{}/rattle", env::var("OUT_DIR").unwrap());
    std::fs::create_dir_all(&out_dir).unwrap();

    // 1. cargo-rattle: prove the Rattle crate, build it into a shared
    //    object, and write Rust bindings for its exports. The `cargo::`
    //    lines it prints tell Cargo how to link the result.
    let tool = env::var("CARGO_RATTLE").unwrap_or_else(|_| "cargo-rattle".to_owned());
    let output = Command::new(&tool)
        .args(["build", "--cargo", "--out-dir", &out_dir, "../rattle/adder"])
        .output()
        .unwrap_or_else(|error| panic!("can't run {tool}: {error}"));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "cargo-rattle failed");
    print!("{}", String::from_utf8_lossy(&output.stdout));

    // 2. rattle-boundary: generate runtime checks from the same source.
    //    `--module` omits the inner allow attributes, because the
    //    client includes the file as a module.
    let gen = env::var("RATTLE_BOUNDARY_BIN")
        .expect("set RATTLE_BOUNDARY_BIN to the rattle-boundary binary");
    let checks = format!("{out_dir}/checks.rs");
    let output = Command::new(&gen)
        .args(["gen", "--module", "--out", &checks, "../rattle/adder/src/lib.rt"])
        .output()
        .unwrap_or_else(|error| panic!("can't run {gen}: {error}"));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "rattle-boundary failed");

    println!("cargo::rerun-if-env-changed=CARGO_RATTLE");
    println!("cargo::rerun-if-env-changed=RATTLE_BOUNDARY_BIN");
    println!("cargo::rerun-if-changed=../rattle/adder/src/lib.rt");
    println!("cargo::rerun-if-changed=../rattle/adder/proofs/Lib.antt");
}