//! §6: the four pattern forms — `_`, a literal, a binding, and a case with its
//! fields — and a tuple of them.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Printed;
use super::literals::lit_text;
use crate::tree::Pattern;

pub(super) fn pattern_text(pattern: &Pattern) -> Printed {
    let mut text = Printed::new();
    match pattern {
        Pattern::Wild => text.write("_"),
        Pattern::Lit(literal) => text.field("value", lit_text(literal)),
        Pattern::Bind(name) => text.write(name),
        Pattern::Variant { path, fields } => {
            text.write(&path.join("::"));
            if let Some(fields) = fields {
                text.write(" { ");
                text.list("fields", fields, |(field, pattern)| {
                    case_field(field, pattern)
                });
                text.write(" }");
            }
        }
        Pattern::Tuple(patterns) => {
            text.write("(");
            text.list("items", patterns, pattern_text);
            if patterns.len() == 1 {
                text.write(",");
            }
            text.write(")");
        }
    }
    text.mark()
}

/// One field of a case pattern: the field's name and the pattern it binds, or the
/// binding alone when the two are the same name.
fn case_field(field: &str, pattern: &Option<Pattern>) -> Printed {
    let mut text = Printed::new();
    match pattern {
        Some(binding @ Pattern::Bind(bound)) if bound == field => {
            text.field("pattern", pattern_text(binding));
        }
        Some(pattern) => {
            text.write(field);
            text.write(": ");
            text.field("pattern", pattern_text(pattern));
        }
        None => text.write(field),
    }
    text.mark()
}
