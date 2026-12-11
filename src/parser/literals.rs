//! A numeric literal's text read as the number it is: an integer from its
//! base, and a float from its digits.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use crate::tree::Float;

/// An integer literal, read from its base, as large as it can be.
pub(super) fn integer(text: &str) -> u128 {
    let clean = text.replace('_', "");
    let (digits, base) = if let Some(rest) = clean.strip_prefix("0x") {
        (rest, 16)
    } else if let Some(rest) = clean.strip_prefix("0o") {
        (rest, 8)
    } else if let Some(rest) = clean.strip_prefix("0b") {
        (rest, 2)
    } else {
        (clean.as_str(), 10)
    };
    u128::from_str_radix(digits, base).unwrap_or(u128::MAX)
}

/// A float literal, as the value it reads back as.
pub(super) fn float(text: &str) -> Float {
    Float::of(text.replace('_', "").parse().unwrap_or_default())
}
