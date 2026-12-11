//! §4: blocks and statements — the body of a function or an example.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::Value;

use super::expressions::expr;
use super::types::ty;
use super::{Failure, Node, Res};
use crate::tree::{Block, Let, Statement};

pub(super) fn block(value: &Value, at: &str) -> Res<Block> {
    let mut node = Node::of(value, at)?;
    let block = Block {
        statements: node.list("statements", statement)?,
        value: node.optional("value", expr)?.map(Box::new),
        value_remark: node.remark_named("value_remark")?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(block)
}

pub(super) fn statement(value: &Value, at: &str) -> Res<Statement> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let statement = match kind.as_str() {
        "let" => Statement::Let(Let {
            mutable: node.boolean("mutable")?,
            name: node.string("name")?,
            ty: node.optional("ty", ty)?,
            value: node.node("value", expr)?,
            remark: node.remark()?,
        }),
        "assign" => Statement::Assign {
            target: node.node("target", expr)?,
            value: node.node("value", expr)?,
            remark: node.remark()?,
        },
        "expr" => Statement::Expr {
            value: node.node("value", expr)?,
            remark: node.remark()?,
        },
        "return" => Statement::Return {
            value: node.optional("value", expr)?,
            remark: node.remark()?,
        },
        "break" => Statement::Break {
            remark: node.remark()?,
        },
        "continue" => Statement::Continue {
            remark: node.remark()?,
        },
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a statement"),
            ));
        }
    };

    node.finish()?;
    Ok(statement)
}
