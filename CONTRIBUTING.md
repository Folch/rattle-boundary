# Contributing

Thanks for considering a contribution.

## Before you start

- Read [AGENTS.md](AGENTS.md): it states the scope rules. Every
  unchecked clause gets a reason; generated modules are self-contained
  and deterministic; there are no external dependencies.
- The README's "What v0 does not check" section is part of the
  contract with users. If your change moves that boundary, update the
  section in the same pull request.

## Development

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

The integration tests compile and run generated code with `rustc`, so
codegen changes are exercised end to end, not just compared as text.

## Demos

- `demo/run.sh`: the mocked demo. No toolchain needed, runs anywhere.
- `demo/real/run.sh`: the real pipeline with the Rattle toolchain.
  Needs Docker; on Apple Silicon it runs under Rosetta emulation.

## Fixtures

Fixtures under `tests/fixtures` are real excerpts from upstream. Keep
their content verbatim; attribution headers may be added on top.