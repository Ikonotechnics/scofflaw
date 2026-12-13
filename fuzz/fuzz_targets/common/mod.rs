//! What the file-set targets (`read`, `reread`) share: how an input becomes a file set, and the schema it is read by.
//!
//! An input is one byte of flags and then the files. Files are split at `0xFF` and a file's name from its text at
//! `0xFE`, two bytes no UTF-8 text holds, so every piece left is checked as UTF-8 on its own (a piece that is not is
//! skipped, as `differential` skips one). A file with no `0xFE` is named `f<n>.scaffold`; a name of its own may be
//! `stacking.scaffold`, which the read takes as the stacking rules. At most `MAX_FILES` files, each at most `MAX_INPUT`
//! bytes, as `differential` caps a text.
//!
//! The flags' low bit asks for small `Limits`, the next bits setting the caps, so the paths that refuse an entry or a
//! file at a cap are reached by inputs a few hundred bytes long.

#![allow(dead_code)]

use scofflaw::{Limits, Parts};
use scofflaw_diff::{MAX_INPUT, zoo};

/// The most files one input is read as.
pub const MAX_FILES: usize = 4;

/// Splits `data` at `0xFF` into at most `MAX_FILES` named texts; `None` for an input past the caps or not UTF-8.
pub fn files_of(data: &[u8]) -> Option<Vec<(String, String)>> {
    let mut files = Vec::new();
    for (no, piece) in data.split(|&b| b == 0xFF).enumerate() {
        if no >= MAX_FILES || piece.len() > MAX_INPUT {
            return None;
        }
        let (name, text) = match piece.iter().position(|&b| b == 0xFE) {
            Some(at) => (std::str::from_utf8(&piece[..at]).ok()?.to_string(), &piece[at + 1..]),
            None => (format!("f{no}.scaffold"), piece),
        };
        files.push((name, std::str::from_utf8(text).ok()?.to_string()));
    }
    Some(files)
}

/// The flags byte and the files after it; `None` as `files_of` gives it, or for an empty input.
pub fn input(data: &[u8]) -> Option<(u8, Vec<(String, String)>)> {
    let (&flags, rest) = data.split_first()?;
    Some((flags, files_of(rest)?))
}

/// The schema the conformance corpus reads its file cases by (`tests/conformance.rs`), with small caps when `flags`
/// asks for them.
pub fn schema(flags: u8) -> Parts {
    let mut parts = Parts::default();
    parts.add::<zoo::MeleePart>("Melee");
    parts.add::<zoo::NamePart>("Name");
    parts.add::<zoo::SpotPart>("Spot");
    parts.add::<zoo::Blob>("Blob");
    for name in ["Weight", "Grade", "Terrain", "Opaque", "Note"] {
        parts.add_unchecked(name);
    }
    if flags & 1 == 1 {
        let mut limits = Limits::default();
        let depth = 1 + usize::from((flags >> 1) & 3);
        let mixins = 1 + usize::from((flags >> 3) & 3);
        limits.from_depth = depth;
        limits.mixin_depth = depth;
        limits.mixins = mixins;
        limits.line_mixins = mixins + 1;
        limits.entries = 2 + usize::from(flags >> 5);
        limits.file_bytes = 256 * (1 + usize::from(flags >> 5));
        // The caps on what is flattened share bits with the caps above: a line of 1, 3, 5 or 7 parts by the bits of
        // `mixins`, a read of 2 to 23 by the bits of `entries`.
        limits.line_parts = 2 * mixins - 1;
        limits.read_parts = 2 + 3 * usize::from(flags >> 5);
        parts.set_limits(limits);
    }
    parts
}

/// The files borrowed, as the read takes them.
pub fn borrowed(files: &[(String, String)]) -> Vec<(&str, &str)> {
    files.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect()
}

/// The input written back: the inverse of `input`, for the seed writer.
pub fn encode(flags: u8, files: &[(&str, &str)]) -> Vec<u8> {
    let mut out = vec![flags];
    for (no, (name, text)) in files.iter().enumerate() {
        if no > 0 {
            out.push(0xFF);
        }
        out.extend_from_slice(name.as_bytes());
        out.push(0xFE);
        out.extend_from_slice(text.as_bytes());
    }
    out
}
