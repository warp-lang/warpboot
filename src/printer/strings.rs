//! §8 rule 8: a string in its smallest escape set, interpolation included.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::expressions::expr;
use crate::tree::StringPart;

/// A string in its smallest escape set (§8 rule 8), quotes included.
pub(super) fn string_literal(parts: &[StringPart]) -> String {
    let mut out = String::from("\"");
    for part in parts {
        match part {
            StringPart::Text(text) => {
                for character in text.chars() {
                    match character {
                        '\\' => out.push_str("\\\\"),
                        '"' => out.push_str("\\\""),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        '{' => out.push_str("{{"),
                        '}' => out.push_str("}}"),
                        character if character.is_control() => {
                            out.push_str(&format!("\\u{{{:x}}}", character as u32));
                        }
                        character => out.push(character),
                    }
                }
            }
            StringPart::Expr(expression) => {
                out.push('{');
                out.push_str(&expr(expression, 0));
                out.push('}');
            }
        }
    }
    out.push('"');
    out
}
