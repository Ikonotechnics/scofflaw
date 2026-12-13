# scofflaw-fuzz

cargo-fuzz over scofflaw's own decoder, held against RON 0.10.1 by the comparator in `../diff`. Not
published, and its own workspace root, so RON and libFuzzer never enter the library's dependency tree.

Four targets, the `[[bin]]` tables of `Cargo.toml`: `differential`, and `read`, `reread` and `fields` (below), which
hold the library against itself. The gate reads that list from the manifest, so a target added there is formatted and
run by the gate, or the gate reads red until `FUZZ_RUNS` of `tools/gate.py` says how to run it.

`differential`: an input is one byte naming the zoo type (its index in `TYPES` of `tests/zoo/mod.rs`,
wrapped) and then the text, at most `MAX_INPUT` bytes of `diff/src/generator.rs` (a longer one is skipped; `python3
tools/gate.py --max-len` prints the `-max_len` that keeps libFuzzer inside it, one more for the type byte). Bytes that
are not UTF-8 are skipped. Seven checks panic on a difference, each naming the text: a `Disagree` (with the type and
both answers; a refusal of ours by a departure where RON accepts is one unless the text shows that departure),
the skip against the read, the end-finder against the lexer and against RON, a part's name against the
lexer and against RON, and the byte scanner against the derived read. A panic inside either decoder is a crash too.

## What it needs

- `cargo-fuzz` (0.13.2 here).
- The nightly that `rust-toolchain.toml` pins, `nightly-2026-11-18`: `rustup toolchain install nightly-2026-11-18
  --profile minimal`.

## The gate's two minutes

`python3 tools/gate.py --only fuzz-smoke` from the crate root runs every target in turn, `differential` for 60 s and
`read`, `reread` and `fields` for 20 s each, each from fresh seeds and a corpus in a temp directory. So it writes nothing
here but the seeds directories (`seeds/`, `seeds-read/`, `seeds-reread/`, `seeds-fields/`, each emptied and written
again each run) and `artifacts/<target>/` (made each run, holding a crash's input when there is one); none is in git.
`--self-test --only fuzz-smoke` proves each target reads red, each on a copy of the library with one fault planted that
must crash it inside its time: `true` read as `false` and every refusal named `Underscore` (`differential`), a
`read_owned` that drops each line's last part and a child that takes none of its parent's verbs (`read`), a `reread`
that never lists an added entry and one that squeezes out the space between two tokens (`reread`), and a `write_int`
that writes one more than asked (`fields`).

## An hour on any machine

From the crate root:

```
python3 tools/gate.py --seeds
cd fuzz
cargo fuzz run differential corpus/differential seeds -- -max_total_time=3600 -max_len=$(python3 ../tools/gate.py --max-len)
```

`seeds/` is written from `corpus/value` by that first line (with the other targets' seeds), never by hand, and is not
in git. `corpus/differential/` is
what libFuzzer keeps between runs. It is not in git: none has been committed yet. Shrink it with `cargo fuzz cmin
differential corpus/differential` when it has grown. 0.1.0 waits on 24 clean hours at least (The hours,
below).

## Three more targets: `read`, `reread`, `fields`

Added 2026-12-11 for a first cloud run. Each holds the library against itself, not against RON:

- `read`: a file set (a flags byte, then files split at `0xFF`, each name split from its text at `0xFE`; see
  `fuzz_targets/common/mod.rs`) read by `read`, `read_owned`, `reread`, `origins_all` and `origins_of`, which must
  agree; every part is decoded as a `Value` and as its zoo type. The flags' low bit sets small `Limits`. At the
  default `Limits` the set is read once more with a new last file of entries under ids nothing names: nothing read
  before may move, and a child of `from` alone must hold its parent's line.
- `reread`: two file sets split at `0xFD`; `reread`'s lists checked against both reads, and against the re-read the
  other way, and every entry it leaves unlisted decoded both times: each part and effect must read the same.
- `fields`: a part's text, a field name and a value split at `0xFF`, through every function of `scofflaw::fields`;
  what is written must read back.

Their seeds come from `corpus/file` and `corpus/value` by `python3 tools/gate.py --seeds` (from the crate root), which
writes `seeds-read/`, `seeds-reread/` and `seeds-fields/` beside `seeds/`, none in git: each file case as one file set
(once plain, once with small limits), each case against the next, against itself with one digit changed and against itself with
a space put between two digits, and every part-like text with a field name and a value. Then, from here:

```
cargo fuzz run read corpus/read seeds-read -- -max_len=8192
cargo fuzz run reread corpus/reread seeds-reread -- -max_len=8192
cargo fuzz run fields corpus/fields seeds-fields -- -max_len=4096
```

## The hours

0.1.0 waits on 24 clean hours of fuzzing at least: at least 12 on `differential`, the one target held against
RON, and at least 2 on each of `read`, `reread` and `fields`, counted in wall hours a target on code unchanged since.
A crash or a disagreement ends the count, and it starts again on the fix.

## A crash

libFuzzer stops and writes the input to `artifacts/<target>/crash-<hash>` (`artifacts/differential/` for the
differential); the panic above it names the type and the text, or the files. Run that file alone to see it again:

```
cargo fuzz run differential artifacts/differential/crash-<hash>
```

Each crash becomes a case and a fix: a new `corpus/value/<name>.ron` with its `// cites:` and `// type:`
lines and the text, written new rather than copied when it came from a shipped world, its `.expect` from
`diff/`'s `expect`; then the decoder fixed until `diff/` and the conformance tests are green with it. Delete the artifact
once its case is in.
