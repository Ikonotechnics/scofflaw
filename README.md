# scofflaw

scofflaw reads `.scaffold` files: data files that describe the things in a game (items, terrain, creatures) as lists
of named parts. One entry can start from another (`from`), mix in others (`with`), drop parts it inherited and patch
single fields of them, much as Cataclysm: DDA's JSON does with `copy-from`. scofflaw works all of that out and hands
back each entry as a plain, flat list of parts. Each part stays text until you decode it into your own type with serde.

Plain serde and RON can read one file into one struct. scofflaw is for when your data has inheritance: hundreds of
entries that share parents and mixins across many files, where you want the flattened result, clear errors that point
at the file, line and column, and a report of what came from where.

It has no unsafe code, does no IO (you hand it the files' text), and has no dependency on Bevy or any game engine.

## Add it

```toml
[dependencies]
scofflaw = "0.1"
serde = { version = "1", features = ["derive"] }
```

It needs Rust 1.88 or newer.

## A first program

```rust
use scofflaw::{Parts, read_owned};
use serde::Deserialize;

#[derive(Deserialize)]
struct Melee { bonus: i64, sides: i64 }

let file = r#"[
    (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
    (id: "sword", from: "blade", overwrites: [Melee(sides: 8)]),
    (id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]),
    (id: "keen sword", from: "sword", with: ["sharp"]),
]"#;

let read = read_owned(&Parts::default(), &[("weapons.scaffold", file)]);
for entry in read.concrete() {
    let line = entry.line.as_ref().expect("this file has no mistakes");
    let melee: Melee = line.get::<Melee>().expect("every entry here has one").expect("it decodes");
    println!("{}: {:+} d{}", entry.id, melee.bonus, melee.sides);
}
```

This prints:

```text
sword: +0 d8
keen sword: +2 d8
```

`blade` and `sharp` are abstract: they exist only to be inherited, so `concrete` leaves them out. In a real program,
handle the `Err` and `None` cases instead of calling `expect`; `examples/basic.rs` shows how, and runs with
`cargo run --example basic`.

## Where to go next

- **[docs/FORMAT.md](docs/FORMAT.md)**: what each feature of a `.scaffold` file does, with every example's flattened
  result. Start here to write files.
- **[docs/SPEC.md](docs/SPEC.md)**: the exact grammar, and the parts of RON that scofflaw does not accept.
- **The API**, in the crate's rustdoc (`cargo doc --open`):
  - `read_owned(schema, files)` reads and keeps the result, with where every part came from.
  - `read(schema, files, take)` is the fast read: it lends the result to a closure without copying the text.
  - `reread(previous, schema, files)` reads again and says which entries, parts and fields changed.
  - `origins_of` and `origins_all` say which entry and file each part and field came from.
  - `fields` reads and edits a part's text by field name without decoding it.
  - `to_string(value)` and `to_string_with(value, style)` write any serde value as text the reader reads back;
    `part_to_string`, `NewEntry`, `write_entries` and `differences` write whole `.scaffold` files from a program.

## Mistakes in files

A mistake never stops a read. A file that cannot be read at all comes back in `Read::faults` and none of its entries
are kept. An entry that is wrong (a missing parent, an overwrite of a part it does not have) is kept with its `line`
set to the reason. Everything else reads as usual. A part whose text does not decode into your type gives an `Error`
that names the file, line and column it came from, even when an overwrite rewrote it.

Tell the schema your part types and misspelt names are caught too. With `parts.add::<Melee>("Melee")`, a part or an
overwrite naming a field `Melee` does not have (`Melee(side: 8)`) is that entry's error, with the near name offered
(`did you mean sides?`); without it, such an overwrite would be added to the part and ignored by serde. A part added
with `add_unchecked` takes any field. `parts.set_strict(true)` makes a part name the schema does not hold
(`Meele(...)`) an error as well; by default it reads as a part of that name.

## Safety and limits

- **No unsafe code and no IO.** Nothing under `src/` opens a file, a socket or a process. You pass in every text and
  the name its faults should show.
- **Limits.** `Limits` caps a file's bytes, a read's entries, the depth of `from` chains, how many mixins an entry
  names and how deeply they nest, how many distinct mixins one line takes, how many parts one flattened line holds,
  and how many parts a whole read flattens. Past a cap, the file or entry becomes a fault, never a panic. Set your own
  with `Parts::set_limits`. Because a child holds a copy of its parent's line, lower `read_parts` to cap a read's
  memory when files come from people you do not trust.
- **Escaped output.** A control character or bidirectional override in a file name, id or value is written as
  `\u{..}` in every fault and error, so printing one cannot act on a terminal.
- **Repeatable reads.** The read's hash maps use a fixed seed, so the same files read the same way on every run and
  machine. The cost is that someone who writes the files could pick ids that collide on purpose and slow a read down.

## Working on scofflaw

[CONTRIBUTING.md](CONTRIBUTING.md) covers the checks a change must pass, the fuzz targets, CI and where the rules
behind the library are written down.

Licence: MIT OR Apache-2.0.

"RON's sin gonna be taxed, believe that."
