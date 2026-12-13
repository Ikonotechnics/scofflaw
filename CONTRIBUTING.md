# Working on scofflaw

This file is for changing the library. To use it, start with [README.md](README.md).

## The gate

Every change must leave the gate green:

```sh
python3 tools/gate.py
```

`--list` names every check and the controls each one plants, `--only <check>` runs one, and `--self-test` plants each
control in a copy of the tree and expects the check to go red, so a check that has stopped checking shows up. The
checks are: the tests in debug and release, clippy (crate, `diff/` and `fuzz/`), rustfmt, `docs/SPEC.md` against
`corpus/`, no unsafe, no IO, the default build exposing nothing of the `testing` feature, `cargo deny` and
`cargo audit`, the differential test against RON 0.10.1 in `diff/`, a short run of every fuzz target, and the clippy
lints of `Cargo.toml`.

The gate runs on Rust 1.99.1 and, for `fuzz/`, the nightly `fuzz/rust-toolchain.toml` pins. `cargo-deny`,
`cargo-audit` and `cargo-fuzz` must be installed; a check whose tool is missing reads red, never skipped. The library
itself builds on Rust 1.88 (`rust-version` in `Cargo.toml`), the first release with `let` chains; CI checks that too.

`docs/FORMAT.md` is held to the code by `tests/format_guide.rs`: change what the library does and that test shows
which example to update.

## CI

`.github/workflows/gate.yml` runs the gate on every push, one check a step. The checks that need only the toolchains
run in one job; `deny`, `audit` and `fuzz-smoke`, which need tools built from source, run in a second.

## Fuzzing

`fuzz/` holds four cargo-fuzz targets (`differential`, `read`, `reread` and `fields`). `fuzz/README.md` says what each
one checks, how long to run it and what past runs found. The gate's `fuzz-smoke` check runs `differential` for 60
seconds and the others for 20 seconds each.

## The name

The crate was first named `scaffold`, a name crates.io already holds; the files it reads keep the `.scaffold`
extension.
