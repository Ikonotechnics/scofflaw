//! 128-bit integers against RON 0.10.1 as `diff/` links it (docs/SPEC.md, Reading rules). No
//! crate in `diff/Cargo.lock` turns on RON's `integer128` feature, so RON refuses an `i128` or a `u128` by serde's own
//! default before reading its text, and so does scofflaw, by the same message, as `Custom`.

use scofflaw::ErrorKind;
use scofflaw_diff::zoo::Decoder;
use scofflaw_diff::{Ours, Ron};
use serde::Deserialize;
use serde::de::DeserializeOwned;

#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "read only to be refused")]
struct Signed {
    n: i128,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "read only to be refused")]
struct Unsigned {
    n: u128,
}

/// Both refuse `text` as a `T`, RON by `message` and scofflaw by `Custom(message)`.
fn both_refuse<T: DeserializeOwned + std::fmt::Debug>(text: &str, message: &str) {
    let ron = Ron.decode::<T>(text);
    let ours = scofflaw::from_str::<T>(text);
    assert!(ron.is_err(), "{text:?}: RON accepts {ron:?}");
    assert!(ron.as_ref().is_err_and(|e| e.contains(message)), "{text:?}: RON's error {ron:?}");
    assert!(
        ours.as_ref().is_err_and(|e| e.kind == ErrorKind::Custom(message.to_string())),
        "{text:?}: ours {ours:?}"
    );
    assert!(Ours.decode::<T>(text).is_err(), "{text:?}: ours accepts");
}

#[test]
fn a_128_bit_integer_is_refused_as_ron_refuses_it() {
    both_refuse::<i128>("1", "i128 is not supported");
    both_refuse::<i128>("-1", "i128 is not supported");
    both_refuse::<u128>("1", "u128 is not supported");
    both_refuse::<Signed>("(n: 1)", "i128 is not supported");
    both_refuse::<Unsigned>("(n: 340282366920938463463374607431768211455)", "u128 is not supported");
}
