//! §5 and §6: what a number, a float, and a boolean print as, and the literal a
//! pattern matches.
//!
//! Numbers print in decimal with no separators, and a float prints in the
//! shortest form that reads back as the same value (§8 rule 7).
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Printed;
use super::strings::text_literal;
use crate::tree::{Float, Lit};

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
pub(super) fn lit_text(literal: &Lit) -> Printed {
    match literal {
        Lit::Int(number) => Printed::of(&int_text(*number)),
        Lit::Float(number) => Printed::of(&float_text(*number)),
        Lit::String(text) => text_literal(text),
        Lit::Bool(value) => Printed::of(&bool_text(*value)),
    }
}
