//! Writes each value case's `.expect` from RON, the oracle: `expect corpus/value/a.ron corpus/value/b.ron ...`.
//!
//! A case with a `// departure:` header is skipped (our own answer, a refusal RON does not give) after a check that
//! RON does read its text (`departure_case_problem`, which `diff/tests/differential.rs` also holds every such case to),
//! and so is a case whose `.expect` already begins `error:` (written by hand). A case RON
//! refuses with no hand-written `.expect` is
//! reported with RON's error and nothing is written; a hand-written `error:` on a case that is no departure while RON
//! accepts is reported too. The exit code is 1 when any case was reported that way.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

/// The crate's tests' shared module, for its one case-header reader.
#[path = "../../../tests/common/mod.rs"]
mod common;

use common::header;
use scofflaw_diff::zoo::{TYPES, decode_as};
use scofflaw_diff::{Ron, departure_case_problem};

fn main() -> ExitCode {
    let mut problems = 0;
    let (mut written, mut skipped) = (0, 0);
    for arg in std::env::args().skip(1) {
        let path = Path::new(&arg);
        let Ok(text) = fs::read_to_string(path) else {
            eprintln!("cannot read {arg}");
            problems += 1;
            continue;
        };
        let expect = path.with_extension("expect");
        let hand = fs::read_to_string(&expect).ok().filter(|e| e.starts_with("error:"));
        let departure = header(&text, "departure");
        let Some(ty) = header(&text, "type") else {
            eprintln!("{arg}: no `// type:` header");
            problems += 1;
            continue;
        };
        let Some(result) = decode_as(&Ron, ty, &text) else {
            eprintln!("{arg}: the zoo has no type {ty} (it has {TYPES:?})");
            problems += 1;
            continue;
        };
        if let Some(departure) = departure {
            // The departure's `.expect` is ours; RON must read the text, or the case names no departure.
            if let Some(why) = departure_case_problem(ty, &text) {
                eprintln!("{arg}: departure {departure}, yet {why}");
                problems += 1;
            } else {
                println!("skipped {arg}: departure {departure}, its .expect is ours");
                skipped += 1;
            }
            continue;
        }
        match (result, hand) {
            (Ok(_), Some(_)) => {
                eprintln!(
                    "{arg}: RON accepts, yet the hand-written .expect says error and the case is no departure"
                );
                problems += 1;
            }
            (Ok(dump), None) => {
                if let Err(e) = fs::write(&expect, format!("{dump}\n")) {
                    eprintln!("cannot write {}: {e}", expect.display());
                    problems += 1;
                } else {
                    written += 1;
                }
            }
            (Err(_), Some(_)) => {
                println!("skipped {arg}: RON refuses and the .expect is hand-written");
                skipped += 1;
            }
            (Err(e), None) => {
                eprintln!("{arg}: RON refuses ({e}) and there is no hand-written `error:` .expect");
                problems += 1;
            }
        }
    }
    println!("{written} written, {skipped} skipped, {problems} to look at");
    if problems > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
