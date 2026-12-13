# The conformance corpus

Cases written new for this crate (never copied from a shipped world). Each case cites the productions of
`docs/SPEC.md` it exercises; `python3 tools/gate.py --only spec` reads red on a production no case cites.

## Value cases: `value/<name>.ron`

The first lines are comments, then the text:

```
// cites: P-a, P-b
// type: <ZooType>             a name of tests/zoo/mod.rs (`zoo::TYPES`)
// departure: <Variant>        only a case that SPEC.md's Departures table refuses
<the text>
```

The text decoded is the whole file, header lines included (they are line comments), so a position counts them. The
sibling `<name>.expect` is one line:

- the zoo value's `{:?}`, written by `diff/`'s `expect` binary from RON 0.10.1 (the oracle), or
- `error: <kind> at L:C`, written by hand, where `<kind>` is exactly one of `Refused(<Departure>)`, `Expected`,
  `Unexpected`, `Eof`, `NumberRange`, `Custom` (the variant name only), and `L:C` follows SPEC.md's span rule.

A departure case always has `error: Refused(<its variant>)`, at the first character of the form. A case RON refuses has
a hand-written `error:` too. `expect` skips both and prints what it skipped.

The kinds and positions follow these rules. They were set by hand before the decoder existed and reconciled with it on
2026-11-20, each disagreement looked at on its own; a case that disagrees with the decoder
is looked at, never rewritten blind.

- `Refused(<Departure>)`: the form's first character (a sign included); `TooDeep` at the 129th open bracket. Where a
  form is two departures, or a departure and another fault, the one the lexer meets first.
- `Expected`: a token stands there, of the wrong kind for the place (a string where an integer is read, an identifier
  where an integer is read, a value where `,` or the closer is needed, a closer where a value is needed, a name before a
  form whose type has no name, a `(` after a gap where a tuple struct's name wants it at once); the position is that
  token's first character.
- `Unexpected`: a character that begins no token, text left after the value, an escape the grammar has no form for, a
  closing bracket that closes no open bracket of its kind, a struct name that is not the type's (at the name), or a
  literal that goes wrong inside (a number or a char): at the character where it goes wrong (`1e` at the `e`, `0x` at
  the `x`, `0x1g` at the `g`, `'ab'` at the `b`, `''` at the second quote).
- `Eof`: the text ended inside a form (an unclosed bracket, string, char or block comment); at the end of the text,
  one past its last character (line 1 more, column 1, when the text ends in a line feed).
- `NumberRange`: a whole number out of its type's range, or a hex integer past 64 bits whatever the type; at the
  number's first character.
- `Custom`: serde's own refusal after a well-formed read: an unknown or doubled field, an unknown variant, a missing
  field or tuple element, a value no variant of an untagged enum takes; at the field's or variant's name, at the first
  character of the value for an untagged enum, at the tag's value for an internally tagged one, and at the closing
  bracket for a missing field or element.

## File cases: `file/<name>/`

One or more `.scaffold` files (read together, in name order, under the fixed schema of `tests/conformance.rs`),
`cites.txt` (`cites: P-a, P-b`, and for a departure case a second line `departure: <Variant>`) and `expect.txt`, the
dump of `tests/conformance.rs`: one line per entry, part, decoded part, drop, use, field, clash and fault, with `|`
between columns.

`expect.txt` is written by `CORPUS_WRITE=1 cargo test --test conformance` at the corpus's base, from the read, which
reads every file on scofflaw's own lexer. The cases written before the lexer had theirs
from the RON-backed reader, and each reads byte for byte the same on the lexer. A written `expect.txt` is looked at
before it is committed: a whole-file fault is the decoder's error as its `Display` shows it (`line L, column C: <kind>,
near ...`), its kind and position by the value cases' rules above.

A departure case's read refuses by its departure: the whole file faults (a departure in the file's structure, or in a
`uses` effect, which the read checks in full), or the part's decode refuses it (a departure in a part or an overwrite,
which the read captures by its end alone), or for `Base64Bytes`, which only a byte buffer's read can see,
the decode line errs. Its `expect.txt` must say `<Variant> is outside scofflaw's subset of RON`, and `file_cases_are_well_formed` checks that, and
that no case holds a `pending` file. A decode line's error is placed where the part stands: in its file, by file name, line and column (`dep_base64bytes` at 2:28, column 6 of the part's own text),
or, for a part an overwrite or a stack rewrote, in the rewritten text, naming both files (`tests/spans.rs` holds that
form; the zoo has no part with named fields and a byte buffer to write a case of it).

A part's faults show as `refused` lines: after a line's `decode` lines, the dump writes `refused|<id>|<name>|<error>`
for each part whose untyped decode (`from_part` into `IgnoredAny`) is refused, a departure or a text that is no value,
the error placed where the part stands, as a decode line's is. A part in its own file is refused at the line and column
the whole file faulted at in an earlier version (`dep_toodeep` at 1:149, its 126th bracket and the file's 129th); a part an
overwrite rewrote is refused in the rewritten text (`dep_in_overwrite`, `dep_in_overwrite_string`).

`file_reads_agree_with_the_zoo` reads each case's files once more through the zoo's `Vec<EntryLine>` (a stacking file
through `Vec<StackLine>`): the file grammar is stated twice, in the library's `Entry`, `UseEntry` and `StackRule` and in
the zoo's types, and the two must refuse the same files with the same error. The zoo reads every part and overwrite in
full, so where it refuses a file the read keeps whole, the read must refuse a part the file wrote with the zoo's kind,
at the zoo's line and column for a part in its file. Each `file_fault_*` case holds one fault of
the file grammar.
