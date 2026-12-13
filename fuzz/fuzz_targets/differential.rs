//! scofflaw's decoder against RON 0.10.1 under libFuzzer, and its skip against its
//! own read, its end-finder and a part's name against its lexer, its end-finder
//! against RON where RON reads the input as a list and a part's name against RON where RON reads the input as an
//! enum's newtype variant, and its byte scanner against its derived
//! read, the whole input read as a file.
//!
//! An input is one byte naming the zoo type (its index in `zoo::TYPES`, wrapped) and then the text. Bytes that are not
//! UTF-8 are skipped, and so is a text longer than `MAX_INPUT`: the gate's `fuzz-smoke` passes `-max_len` one more than
//! it, so none reaches the guard there, but a run without that flag (an hour by hand, a crash file run alone) may. Each
//! of the seven checks below panics on a difference (a `Disagree`; the skip against the read; the end-finder against the
//! lexer and against RON; a part's name against the lexer and against RON; the byte scanner against the derived read),
//! and so does any panic inside either decoder, which libFuzzer keeps as a crash.

#![no_main]

use libfuzzer_sys::fuzz_target;
use scofflaw_diff::{
    MAX_INPUT, Verdict, compare, ends_disagree, names_disagree, paths_disagree, ron_ends_disagree,
    ron_names_disagree, skip_disagrees, zoo,
};

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    if rest.len() > MAX_INPUT {
        return;
    }
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    let ty = zoo::TYPES[usize::from(pick) % zoo::TYPES.len()];
    if let Verdict::Disagree(why) = compare(ty, text) {
        panic!("{ty}, {text:?}: Disagree({why})");
    }
    if let Some(why) = skip_disagrees(text) {
        panic!("{text:?}: the skip differs from the read: {why}");
    }
    if let Some(why) = ends_disagree(text) {
        panic!("{text:?}: the end-finder differs from the lexer: {why}");
    }
    if let Some(why) = ron_ends_disagree(text) {
        panic!("{text:?}: the end-finder differs from RON: {why}");
    }
    if let Some(why) = names_disagree(text) {
        panic!("{text:?}: a part's name differs from the lexer's first token: {why}");
    }
    if let Some(why) = ron_names_disagree(text) {
        panic!("{text:?}: a part's name differs from RON's: {why}");
    }
    if let Some(why) = paths_disagree(text) {
        panic!("{text:?}: the byte scanner differs from the derived read: {why}");
    }
});
