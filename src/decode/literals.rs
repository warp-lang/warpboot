//! A literal's value: the number, string or boolean a pattern matches.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::Value;

use super::{Failure, Node, Res};
use crate::tree::Lit;

pub(super) fn lit(value: &Value, at: &str) -> Res<Lit> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let lit = match kind.as_str() {
        "int" => Lit::Int(node.integer("value")?),
        "float" => Lit::Float(node.float("value")?),
        "string" => Lit::String(node.string("value")?),
        "bool" => Lit::Bool(node.boolean("value")?),
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a literal"),
            ));
        }
    };

    node.finish()?;
    Ok(lit)
}
