//! `docs/FORMAT.md` shows what each feature of a `.scaffold` file flattens to. This test reads every example there and
//! holds the guide to what the library does, so the guide cannot drift from the code.
//!
//! An example is one or more ```` ```ron ```` blocks, the files, then a ```` ```text ```` block, what they read to. The
//! files are named `a.scaffold`, `b.scaffold` and so on in order, except one whose first line is
//! `// stacking.scaffold`, which is the stacking file. The read knows every part a stacking rule names.

#![allow(clippy::panic, clippy::expect_used, clippy::indexing_slicing)]

use std::fmt::Write as _;

use scofflaw::{Parts, Read, read_owned};

const GUIDE: &str = include_str!("../docs/FORMAT.md");

/// What a read came to, written the way the guide shows it: each fault, then each non-abstract entry with its parts in
/// order, its `uses` verbs and its clashes.
fn render(read: &Read) -> String {
    let mut out = String::new();
    for fault in &read.faults {
        writeln!(out, "fault: {fault}").expect("a String takes a write");
    }
    for entry in read.concrete() {
        match &entry.line {
            Ok(line) => {
                let parts: Vec<&str> = line.parts.iter().map(|part| &*part.text).collect();
                writeln!(
                    out,
                    "{}: {}",
                    entry.id,
                    if parts.is_empty() { "(no parts)".to_string() } else { parts.join(", ") }
                )
                .expect("a String takes a write");
                for used in &line.uses {
                    writeln!(out, "  uses {}: {}", used.verb, used.effects.join(", "))
                        .expect("a String takes a write");
                }
                for clash in &line.clashes {
                    writeln!(out, "  {clash}").expect("a String takes a write");
                }
            }
            Err(why) => writeln!(out, "{}: left out: {why}", entry.id).expect("a String takes a write"),
        }
    }
    out
}

/// One example of the guide: its files, each a name and its text; the text it shows; and the line that text starts on.
type Example = (Vec<(String, String)>, String, usize);

/// Each example of the guide, in order.
fn examples() -> Vec<Example> {
    let mut examples = Vec::new();
    let mut files: Vec<(String, String)> = Vec::new();
    let mut lines = GUIDE.lines().enumerate();
    while let Some((no, line)) = lines.next() {
        let kind = match line.trim_end() {
            "```ron" => "ron",
            "```text" => "text",
            _ => continue,
        };
        let mut body = String::new();
        for (_, line) in lines.by_ref() {
            if line.trim_end() == "```" {
                break;
            }
            body.push_str(line);
            body.push('\n');
        }
        if kind == "ron" {
            let name = if body.starts_with("// stacking.scaffold") {
                "stacking.scaffold".to_string()
            } else {
                let letter = char::from(b'a' + u8::try_from(files.len()).expect("few files an example"));
                format!("{letter}.scaffold")
            };
            files.push((name, body));
        } else if !files.is_empty() {
            examples.push((std::mem::take(&mut files), body, no + 1));
        }
    }
    assert!(files.is_empty(), "a ron block at the guide's end has no text block after it");
    examples
}

/// Every part a stacking file names, so the read knows it.
fn parts_of(files: &[(String, String)]) -> Parts {
    let mut parts = Parts::default();
    for (name, text) in files {
        if name == "stacking.scaffold" {
            for piece in text.split("part: \"").skip(1) {
                let part = piece.split('"').next().expect("a part name ends at its quote");
                parts.add_unchecked(part);
            }
        }
    }
    parts
}

#[test]
fn every_example_in_the_format_guide_reads_as_shown() {
    let examples = examples();
    assert!(
        examples.len() >= 10,
        "the guide holds {} examples; the reading of it has gone wrong",
        examples.len()
    );
    let mut wrong = String::new();
    for (files, shown, line) in &examples {
        let named: Vec<(&str, &str)> =
            files.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
        let got = render(&read_owned(&parts_of(files), &named));
        if got != *shown {
            writeln!(
                wrong,
                "docs/FORMAT.md, the text block at line {line}:\n--- shown\n{shown}--- read\n{got}"
            )
            .expect("a String takes a write");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}
