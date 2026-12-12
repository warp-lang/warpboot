//! §6: the four pattern forms — `_`, a literal, a binding, and a case with its
//! fields — and a tuple of them.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::literals::lit_text;
use crate::tree::Pattern;

pub(super) fn pattern_text(pattern: &Pattern) -> String {
    match pattern {
        Pattern::Wild => "_".to_owned(),
        Pattern::Lit(literal) => lit_text(literal),
        Pattern::Bind(name) => name.clone(),
        Pattern::Variant { path, fields } => {
            let text = path.join("::");
            match fields {
                None => text,
                Some(fields) => {
                    let fields: Vec<String> = fields
                        .iter()
                        .map(|(field, pattern)| match pattern {
                            Some(Pattern::Bind(bound)) if bound == field => bound.clone(),
                            Some(pattern) => format!("{}: {}", field, pattern_text(pattern)),
                            None => field.clone(),
                        })
                        .collect();
                    format!("{} {{ {} }}", text, fields.join(", "))
                }
            }
        }
        Pattern::Tuple(patterns) => {
            let patterns: Vec<String> = patterns.iter().map(pattern_text).collect();
            if patterns.len() == 1 {
                format!("({},)", patterns[0])
            } else {
                format!("({})", patterns.join(", "))
            }
        }
    }
}
