//! The one escaping of input in fault and clash text: a file's name, an id, a part's or field's name or a value may
//! hold a control character, and a line a terminal prints must not act on it.

use std::borrow::Cow;

/// Whether `c` is escaped: a control character, or a bidirectional override or isolate (U+202A to U+202E, U+2066 to
/// U+2069), which would make a printed line read in another order than it is written.
pub(crate) fn escaped(c: char) -> bool {
    c.is_control() || ('\u{202a}'..='\u{202e}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c)
}

/// `text` with each escaped character as `\u{..}` in lowercase hex; borrowed when there is nothing to escape. A
/// caller that builds its own fault from a read's ids, file names or part texts puts each through it.
pub fn quote(text: &str) -> Cow<'_, str> {
    if !text.chars().any(escaped) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if escaped(c) {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}
