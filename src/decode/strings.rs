//! §5's string literal: a text part and an interpolation, the two node kinds
//! a string is made of.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::Value;

use super::expressions::expr;
use super::{Node, Res};
use crate::tree::StringPart;

pub(super) fn string_part(value: &Value, at: &str) -> Res<StringPart> {
    let mut node = Node::of(value, at)?;
    let part = if node.map.contains_key("text") {
        StringPart::Text(node.string("text")?)
    } else {
        StringPart::Expr(node.node("expr", expr)?)
    };
    node.finish()?;
    Ok(part)
}
