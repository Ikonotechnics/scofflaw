//! The field scanner (`scofflaw::fields`), a part's text read and edited by field name with no parse, under libFuzzer.
//!
//! The input is a part's text, a field's name and a value's text, split at `0xFF` (a byte no UTF-8 text holds; a piece
//! that is not UTF-8 is skipped). The integer written is the value itself where it reads as one, and otherwise one of
//! a few picked by its length. Each of these panics on a difference, and any panic inside the scanner is a crash too:
//!
//! - Each field `outer_fields` lists, by its first name, reads back by `read_text` as the value it listed (the first
//!   `READ_BACK` names: each is a walk of the whole text, so all of them make an input of many fields quadratic).
//! - `named_fields` agrees with `outer_fields` where it reads the text at all.
//! - A value `read_text` reads, written back by `write_value`, leaves the text as it was.
//! - An integer `write_int` or `write_field` writes reads back by `read_int` as itself.
//! - A value `write_value` writes reads back by `read_text` as itself, for a value of one plain token.

#![no_main]

use libfuzzer_sys::fuzz_target;
use scofflaw::fields::{
    named_fields, outer_fields, read_int, read_text, write_field, write_int, write_value,
};

/// The longest text read: a part's text, as `differential` caps a file.
const MAX_TEXT: usize = 4096;

/// How many of `outer_fields`'s names are read back one by one.
const READ_BACK: usize = 64;

/// A value of one token whose bytes cannot join what stands around it: an identifier or a decimal integer.
fn plain_token(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        Some(c) if c.is_ascii_digit() => value.bytes().all(|b| b.is_ascii_digit()),
        _ => false,
    }
}

fuzz_target!(|data: &[u8]| {
    if data.len() > MAX_TEXT {
        return;
    }
    let mut pieces = data.splitn(3, |&b| b == 0xFF);
    let (Some(text), Some(field), Some(value)) = (pieces.next(), pieces.next(), pieces.next()) else {
        return;
    };
    let (Ok(text), Ok(field), Ok(value)) =
        (std::str::from_utf8(text), std::str::from_utf8(field), std::str::from_utf8(value))
    else {
        return;
    };

    let to = Some(value.parse::<i64>().unwrap_or([0, -1, 7, i64::MIN, i64::MAX][value.len() % 5]));

    let outer = outer_fields(text);
    if let Ok(outer) = &outer {
        let mut seen = std::collections::HashSet::new();
        for (name, listed) in outer.iter().take(READ_BACK) {
            if seen.insert(name.as_str()) {
                assert_eq!(
                    read_text(text, name).as_deref(),
                    Ok(*listed),
                    "outer_fields lists {name:?} as {listed:?}, read_text reads otherwise: {text:?}"
                );
            }
        }
    }
    if let Ok(named) = named_fields(text) {
        let outer = outer.as_ref().expect("named_fields reads a text outer_fields refuses");
        let named: Vec<(String, &str)> = named.into_iter().map(|(n, v)| (n.to_string(), v)).collect();
        assert_eq!(&named, outer, "named_fields and outer_fields differ: {text:?}");
    }

    if let Ok(was) = read_text(text, field) {
        assert_eq!(
            write_value(text, field, was).as_deref(),
            Ok(text),
            "{field:?} written back as it read changes the text: {text:?}"
        );
    }
    let _ = read_int(text, field);

    if let Some(to) = to {
        if let Ok(out) = write_int(text, field, to) {
            assert_eq!(
                read_int(&out, field),
                Ok(to),
                "write_int({field:?}, {to}) reads back otherwise: {text:?} -> {out:?}"
            );
        }
        if let Ok(out) = write_field(text, field, &to.to_string()) {
            assert_eq!(
                read_int(&out, field),
                Ok(to),
                "write_field({field:?}, {to}) reads back otherwise: {text:?} -> {out:?}"
            );
        }
    }
    if let Ok(out) = write_value(text, field, value)
        && plain_token(value)
    {
        assert_eq!(
            read_text(&out, field).as_deref(),
            Ok(value),
            "write_value({field:?}, {value:?}) reads back otherwise: {text:?} -> {out:?}"
        );
    }
    let _ = write_field(text, field, value);
});
