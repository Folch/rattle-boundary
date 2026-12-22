//! A Rust program calling a real verified Rattle library.
//!
//! What is real here:
//! - The Rattle crate (../rattle/adder) is copied verbatim from
//!   cargo-rattle's adder example (Apache-2.0).
//! - cargo-rattle proves it with the Rattle toolchain, compiles it to
//!   a shared object, and writes the bindings included below.
//! - rattle-boundary generated the checks module from the same source.
//!
//! The story: `adder_add_exact` reads two numbers and adds them with
//! no overflow check, because Rattle callers prove `a + b < 2 ^ 32` at
//! build time. A Rust caller cannot prove that. The check generated
//! from the contract enforces it at run time, and turns a silent wrap
//! into a clean error.

// The bindings cargo-rattle wrote for the Rattle crate's exports.
include!(concat!(env!("OUT_DIR"), "/rattle/adder.rs"));

// The checks rattle-boundary generated from the same contract.
// The client only uses the adder_add_exact pair; the others are there
// for callers of the other exports.
#[allow(dead_code)]
mod checks {
    include!(concat!(env!("OUT_DIR"), "/rattle/checks.rs"));
}

fn main() {
    println!("== the real pipeline: Rattle source -> .so -> Rust calls ==");
    println!();

    // A safe export: no contract, it saturates on overflow itself.
    println!("adder_add(2, 3) = {}", adder_add(2, 3));
    println!("adder_add(u32::MAX, 7) = {} (saturates)", adder_add(u32::MAX, 7));
    println!();

    // The exact export is `unsafe`: its contract (`a + b < 2 ^ 32`) is
    // the caller's job, and nothing in the Rattle build proves a Rust
    // caller meets it. The rattle-boundary check does, at run time.
    let (a, b) = (u32::MAX, 1u32);
    if let Err(e) = checks::check_adder_add_exact(a, b) {
        println!("caller with a=u32::MAX, b=1: caught before the call:");
        println!("  {e}");
    } else {
        unreachable!("the contract does not hold");
    }
    // Without the check, the same call goes through: the compiled
    // Rattle code adds without checking, and wraps silently.
    let wrapped = unsafe { adder_add_exact(a, b) };
    println!(
        "unchecked, the same call returned {wrapped}: u32::MAX + 1 wrapped, no error"
    );
    println!();

    // A well-behaved caller: check, call, verify the result.
    checks::check_adder_add_exact(40, 2).expect("contract holds");
    let r = unsafe { adder_add_exact(40, 2) };
    println!("caller with a=40, b=2: check passed, call returned {r}");
    checks::verify_adder_add_exact(r, 40, 2).expect("ensures holds");
    println!("verify confirmed the ensures clause: result ≡ a + b");
}