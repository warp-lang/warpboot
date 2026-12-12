//! §5 and §6: what a number, a float, and a boolean print as, and the literal a
//! pattern matches.
//!
//! Numbers print in decimal with no separators, and a float prints in the
//! shortest form that reads back as the same value (§8 rule 7).
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::strings::string_literal;
use crate::tree::{Float, Lit, StringPart};

/// An integer, in decimal and without separators (§8 rule 7).
pub(super) fn int_text(number: u128) -> String {
    number.to_string()
}

/// A float, in the shortest form that reads back as the same value.
pub(super) fn float_text(number: Float) -> String {
    format!("{:?}", number.value())
}

/// `true` or `false`.
pub(super) fn bool_text(value: bool) -> String {
    value.to_string()
}

/// The literal a pattern matches, printed as the value it is.
pub(super) fn lit_text(literal: &Lit) -> String {
    match literal {
        Lit::Int(number) => int_text(*number),
        Lit::Float(number) => float_text(*number),
        Lit::String(text) => string_literal(&[StringPart::Text(text.clone())]),
        Lit::Bool(value) => bool_text(*value),
    }
}
