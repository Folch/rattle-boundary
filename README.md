# rattle-boundary

[![CI](https://github.com/Folch/rattle-boundary/actions/workflows/ci.yml/badge.svg)](https://github.com/Folch/rattle-boundary/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/rattle-boundary.svg)](https://crates.io/crates/rattle-boundary)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

Turn Rattle contracts into runtime checks for the Rust side of the
boundary.

**Status: v0.** A research tool for a language in research preview, by
an unofficial community project. Not affiliated with or endorsed by
Anthropic.

Rattle proves that a function meets its `requires` and `ensures`
clauses, but only for callers that prove them too. A Rust caller cannot
prove anything, and nothing is checked at run time: the reference says
`requires { P }` means "Each verified caller must prove `P`. Nothing
checks it at run time." The gap is documented at the boundary too:
cargo-rattle lists as a known limit that "Rust callers have to meet
each function's `requires` clause. Nothing proves that they do."

rattle-boundary reads the contracts out of `.rt` source, reports which
clauses can be evaluated for concrete values, and generates a
self-contained Rust module with the checks. Call the generated
`check_*` functions before calling a Rattle export, and a caller that
violates a precondition gets a `Violation` with the clause text and the
argument values, instead of undefined behavior.

The real demo ([`demo/real/`](demo/real/), no mocks: the Rattle toolchain
proves and compiles a real crate, and the client calls the compiled
`.so`) in one run:

```text
== the real pipeline: Rattle source -> .so -> Rust calls ==

adder_add(2, 3) = 5
adder_add(u32::MAX, 7) = 4294967295 (saturates)

caller with a=u32::MAX, b=1: caught before the call:
  adder_add_exact: requires clause violated: a + b < 2 ^ 32 (a=4294967295, b=1)
unchecked, the same call returned 0: u32::MAX + 1 wrapped, no error

caller with a=40, b=2: check passed, call returned 42
verify confirmed the ensures clause: result ≡ a + b
```

```text
.rt source -> parse -> classify -> generate / report / json
```

## What v0 checks

- Free functions (no `self`) whose parameters are numbers, booleans,
  or slices (`&[T]`, `&mut [T]`).
- Clauses built from integer arithmetic (`+`, `-`, `*`, `^`),
  comparisons (`<`, `≤`, `>`, `≥`), equality (`≡`, and `≢` read as
  inequality), boolean connectives (`×`, `⊎`, `→`), and `length` over
  slice parameters. The slice reading `s.now` / `s.old` is the slice
  itself; before the call both are the argument.
- Named and anonymous `requires` / `ensures` clauses.
- Tuple results (`(u8, u8)`) accessed as `result.0` / `result.1`.

For each function with checkable clauses, the generated module gets:

- `check_<name>(params) -> Result<(), Violation>` for the checked
  `requires` clauses, and
- `verify_<name>(result, params) -> Result<(), Violation>` for the
  checked `ensures` clauses.

The module has no dependencies: the `Violation` type and all check
logic are inlined, so it compiles with a bare `rustc` call.

Example, from the verified zlib `bytes` library (a test fixture):

```rattle
pub fn load16(s: &[u8], at: usize) -> u16
    requires { at + 2 ≤ length s.now }
    ensures { specs.Loaded 2 result (drop at s.now) }
```

generates:

```rust
/// Contract of `load16` from tests/fixtures/bytes_excerpt.rt (line 10).
/// - requires `at + 2 ≤ length s.now`: checked
/// - ensures `specs.Loaded 2 result (drop at s.now)`: not checked (unknown function 'specs.Loaded')
pub fn check_load16(s: &[u8], at: usize) -> Result<(), Violation> {
    let __detail = format!("len(s)={}, at={at}", s.len());
    if !((((at as i128).wrapping_add(2i128)) <= (s.len() as i128))) {
        return Err(Violation {
            function: "load16",
            clause: None,
            kind: "requires",
            text: "at + 2 ≤ length s.now",
            detail: __detail,
        });
    }
    Ok(())
}
```

Two runnable demos live in [`demo/`](demo/):

- [`demo/`](demo/run.sh): a Rust client calling a verified Rattle
  library through FFI. The library is mocked (no toolchain needed);
  the contracts and the checks are real.
- [`demo/real/`](demo/real/): the same story without mocks. cargo-rattle
  proves and compiles a real Rattle crate with the real toolchain, and
  the client calls the compiled `.so`. Needs Docker.

## What v0 does not check

Everything below is reported with a reason, never skipped silently:

- Methods with a `self` parameter.
- Spec functions (`specs.*`) and library functions like `take`,
  `drop`, `paste`, `get_elem?`: the AnTT side is out of reach.
- Dependent types, quantifiers, lambdas, list literals, ghost
  parameters, IO clauses (`always`).
- Division and remainder.
- Parameter or result types v0 does not map (`Vec<T>`, project
  structs); the whole function is then reported as skipped.

And the boundary that Rattle itself states still stands: a checked
clause evaluates the contract text against concrete values at run
time. It does not extend the formal proof, and it says nothing about
timing, termination, or memory safety.

## Install

Requires Rust 1.85 or newer. The tool reads source text only; it does
not need the Rattle toolchain.

```sh
# from crates.io
cargo install rattle-boundary

# or from GitHub. The package name is required: the repo also carries a
# demo package with a binary, and cargo install searches the whole
# repo for Cargo.toml files.
cargo install --git https://github.com/Folch/rattle-boundary rattle-boundary

# or from a clone
git clone https://github.com/Folch/rattle-boundary
cd rattle-boundary && cargo install --path .
```

## Usage

```sh
# what is checkable, and why not
rattle-boundary report your_crate/src/lib.rt

# machine-readable output
rattle-boundary parse --json your_crate/src/lib.rt

# generate a check module (standalone: compiles with a bare rustc)
rattle-boundary gen --out checks.rs your_crate/src/lib.rt

# ...or as a module to include into another crate (omits the inner
# allow attributes, which include! rejects)
rattle-boundary gen --module --out checks.rs your_crate/src/lib.rt
```

Then compile `checks.rs` into your Rust project (as a module, or with
`rustc --crate-type lib`) and call `check_*` before the Rattle export.

## Relation to cargo-rattle

cargo-rattle builds Rattle libraries with Bazel/rattleup and writes
Rust bindings; its `NAME_checked` wrappers cover requires clauses it
can read as "simple arithmetic", within its own build flow.
rattle-boundary is standalone: same input source, wider subset,
standalone output module, and an explicit report for every clause.

## Tests

`tests/fixtures` holds excerpts from [anthropics/rattle](https://github.com/anthropics/rattle)
(Apache-2.0, commit `3237c14`) plus one synthetic fixture. The
integration tests generate a module from a fixture, compile it with
`rustc`, link a demo binary against it, and run verdict assertions on
concrete values, so a wrong emission fails the suite.

## License

MIT OR Apache-2.0. Fixture excerpts are Apache-2.0 (c) 2026 Anthropic
PBC, see NOTICE.

This is an unofficial community project. Not affiliated with or
endorsed by Anthropic. Rattle is a research preview; nothing here
changes what its proofs establish or what its threat model excludes.