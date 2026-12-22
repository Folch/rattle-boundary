# Real demo: a Rust program calling a verified Rattle library

This is the end-to-end version of the demo: no mocks. The Rattle
crate is proved and compiled by the real toolchain, the Rust client
calls the compiled library, and the checks come from rattle-boundary
reading the same contracts.

```text
Rattle source (adder) ──cargo-rattle──> .so + Rust bindings ──┐
                                                              ├──> client (Rust)
Rattle source (adder) ──rattle-boundary──> checks.rs ─────────┘
```

## What runs

1. **The Rattle crate** (`rattle/adder`) is cargo-rattle's adder
   example, copied verbatim (Apache-2.0). Its `adder_add_exact`
   export adds two `u32`s with no overflow check, because Rattle
   callers prove `a + b < 2 ^ 32` at build time.
2. **cargo-rattle** proves the crate with the Rattle toolchain
   (rattleup prebuilt, upstream commit `3237c1496`), compiles it to a
   shared object, and writes Rust bindings.
3. **rattle-boundary** generates `checks.rs` from the same source:
   `check_adder_add_exact` and `verify_adder_add_exact`.
4. **The client** calls the export through the bindings. A caller
   that breaks the contract gets a clean `Violation` before the call;
   without the check, the same call wraps silently.

## Run it

Needs Docker. On Apple Silicon, the image runs under linux/amd64
emulation (Rosetta on recent Docker/colima setups; the Rattle
toolchain needs AVX2, which Rosetta provides).

The build takes the toolchain from the `full` tag of
`ghcr.io/nwnuyhs/rattle` (~4 GB): the `latest` tag is a slim image
without the recorded proofs, and proving a crate needs them.

```sh
./run.sh
```

First run is slow: it downloads the full image, then builds Rust and
cargo-rattle under emulation. Later runs are cached. The build targets
go to `/tmp` inside the container, so the repo workspace stays clean.

On a native x86-64 Linux host with the rattleup toolchain, Rust, and
cargo-rattle, the same steps run without Docker:

```sh
cargo build --release                # rattle-boundary
export RATTLE_BOUNDARY_BIN=$PWD/../../target/release/rattle-boundary
cd client && cargo build --release && cargo run --release
```

## Honest notes

- cargo-rattle also generates its own `adder_add_exact_checked`
  wrapper for requires clauses it reads as simple arithmetic. The
  point of this demo is the full pipeline working together, and
  rattle-boundary's standalone coverage of a wider subset (slice
  bounds, `≢`, named clauses, `ensures` verification: see the repo
  README and the mock demo in `demo/`).
- The Rattle toolchain is an unofficial prebuilt
  (mikamika06/rattleup), not verified by Anthropic. Rattle is a
  research preview; see its threat model.
- Under emulation, this exercises the real compiler and the real
  binary; only the CPU is translated.

## Attribution

- `rattle/adder`: cB-Sigma/cargo-rattle, examples/adder, Apache-2.0
  (c) 2026 Abhinav Gautam.
- Base image `ghcr.io/nwnuyhs/rattle`: community image built from
  mikamika06/rattleup's release (Apache-2.0 scripts; Rattle is
  Apache-2.0 (c) 2026 Anthropic PBC).