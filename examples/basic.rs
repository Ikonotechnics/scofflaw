//! The smallest useful program: read two `.scaffold` files, then decode each kept entry's parts into your own types.
//!
//! Run it with `cargo run --example basic`.

use scofflaw::{Parts, read_owned};
use serde::Deserialize;

/// A part type of your own. scofflaw never decodes a part until you ask for the type you want; `get` finds it by the
/// name serde gives the type.
#[derive(Deserialize, Debug)]
struct Melee {
    bonus: i64,
    sides: i64,
}

#[derive(Deserialize, Debug)]
struct Name(String);

const WEAPONS: &str = r#"[
    // An abstract entry is only ever a parent or a mixin: it never comes out as a thing of its own.
    (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
    // `from` starts from a parent's parts; a part of the same name replaces the parent's.
    (id: "knife", from: "blade", parts: [Name("knife"), Melee(bonus: 1, sides: 4)]),
    // `overwrites` patches single fields of an inherited part and leaves the rest.
    (id: "sword", from: "blade", parts: [Name("sword")], overwrites: [Melee(sides: 8)]),
    // `with` lays on mixins, abstract entries kept in another file here.
    (id: "keen sword", from: "sword", with: ["sharp"], parts: [Name("keen sword")]),
]"#;

const MIXINS: &str = r#"[
    (id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]),
]"#;

fn main() {
    // The files' names are only what faults show; scofflaw does no IO, so you read the files yourself.
    let files = [("weapons.scaffold", WEAPONS), ("mixins.scaffold", MIXINS)];

    // `Parts::default()` reads every part as text. Naming a part here matters only for `stacking.scaffold` rules.
    let read = read_owned(&Parts::default(), &files);

    // A file or entry that is wrong is left out and reported here; the rest still reads.
    for fault in &read.faults {
        eprintln!("{fault}");
    }

    for entry in read.concrete() {
        let line = match &entry.line {
            Ok(line) => line,
            Err(why) => {
                eprintln!("{}: {}: {why}", entry.file, entry.id);
                continue;
            }
        };
        // `get` is `None` when the entry has no such part, and `Some(Err(..))` when its text is not a `T`; the
        // error then names the file, line and column the text came from.
        let name = match line.get::<Name>() {
            Some(Ok(Name(name))) => name,
            _ => entry.id.to_string(),
        };
        match line.get::<Melee>() {
            Some(Ok(melee)) => println!("{name}: {:+} to hit, d{}", melee.bonus, melee.sides),
            Some(Err(error)) => eprintln!("{error}"),
            None => println!("{name}: not a weapon"),
        }
    }
}
