//! §8 rule 8: a string in its smallest escape set, interpolation included.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Printed;
use super::expressions::expr;
use crate::tree::StringPart;

/// A string literal: the quotes, and a node for each part inside them.
pub(super) fn string_literal(parts: &[StringPart]) -> Printed {
    let mut text = Printed::new();
    text.write("\"");
    text.separated("parts", parts, "", string_part);
    text.write("\"");
    text
}

/// A string with no interpolation: quotes and the smallest escape set, and no
/// part below it — a name, an `instruction`'s prose, a literal pattern.
pub(super) fn text_literal(text: &str) -> Printed {
    let mut out = Printed::new();
    out.write("\"");
    escaped(&mut out, text);
    out.write("\"");
    out
}

/// One part of a string: text, or the expression an interpolation prints.
fn string_part(part: &StringPart) -> Printed {
    let mut text = Printed::new();
    match part {
        StringPart::Text(value) => escaped(&mut text, value),
        StringPart::Expr(value) => {
            text.write("{");
            text.field("expr", expr(value, 0));
            text.write("}");
        }
    }
    text.mark()
}

/// The bytes `text` prints as, without the quotes (§8 rule 8).
fn escaped(out: &mut Printed, text: &str) {
    for character in text.chars() {
        match character {
            '\\' => out.write("\\\\"),
            '"' => out.write("\\\""),
            '\n' => out.write("\\n"),
            '\r' => out.write("\\r"),
            '\t' => out.write("\\t"),
            '{' => out.write("{{"),
            '}' => out.write("}}"),
            character if character.is_control() => {
                out.write(&format!("\\u{{{:x}}}", character as u32));
            }
            character => {
                let mut buffer = [0; 4];
                out.write(character.encode_utf8(&mut buffer));
            }
        }
    }
}
