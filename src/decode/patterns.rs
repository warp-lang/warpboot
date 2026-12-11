//! §6: patterns — the wildcard, a literal, a binding, a tuple, and a case
//! named by the path that declares it.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::Value;

use super::literals::lit;
use super::{Failure, Node, Res};
use crate::tree::Pattern;

pub(super) fn pattern(value: &Value, at: &str) -> Res<Pattern> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let pattern = match kind.as_str() {
        "wild" => Pattern::Wild,
        "lit" => Pattern::Lit(node.node("value", lit)?),
        "bind" => Pattern::Bind(node.string("name")?),
        "variant" => Pattern::Variant {
            path: node.strings("path")?,
            fields: node.optional_list("fields", |value, at| {
                let mut node = Node::of(value, at)?;
                let field = (node.string("name")?, node.optional("pattern", pattern)?);
                node.finish()?;
                Ok(field)
            })?,
        },
        "tuple" => Pattern::Tuple(node.list("items", pattern)?),
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a pattern"),
            ));
        }
    };

    node.finish()?;
    Ok(pattern)
}
