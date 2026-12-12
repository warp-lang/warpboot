//! §4: blocks and statements — a `let`, an assignment, a discarded expression, a
//! `return`, `break`, and `continue`.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::expressions::expr;
use super::indent;
use super::remarks::remark_on_last_line;
use crate::tree::{Block, Statement};

/// A block, with its opening brace first and its closing brace at `level`.
pub(super) fn block(block: &Block, level: usize) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    for statement in &block.statements {
        out.push_str(&indent(level + 1));
        out.push_str(&statement_text(statement, level + 1));
        out.push('\n');
    }
    if let Some(value) = &block.value {
        out.push_str(&indent(level + 1));
        let text = expr(value, level + 1);
        out.push_str(&remark_on_last_line(&text, &block.value_remark));
        out.push('\n');
    }
    out.push_str(&indent(level));
    out.push('}');
    out.push_str(&match &block.remark {
        Some(remark) => format!(" // {remark}"),
        None => String::new(),
    });
    out
}

fn statement_text(statement: &Statement, level: usize) -> String {
    match statement {
        Statement::Let(binding) => {
            let mut text = String::from("let ");
            if binding.mutable {
                text.push_str("mut ");
            }
            text.push_str(&binding.name);
            if let Some(ty) = &binding.ty {
                text.push_str(": ");
                text.push_str(&super::types::ty(ty));
            }
            text.push_str(" = ");
            text.push_str(&expr(&binding.value, level));
            remark_on_last_line(&text, &binding.remark)
        }
        Statement::Assign {
            target,
            value,
            remark,
        } => remark_on_last_line(
            &format!("{} = {}", expr(target, level), expr(value, level)),
            remark,
        ),
        Statement::Expr { value, remark } => remark_on_last_line(&expr(value, level), remark),
        Statement::Return { value, remark } => remark_on_last_line(
            &match value {
                Some(value) => format!("return {}", expr(value, level)),
                None => "return".to_owned(),
            },
            remark,
        ),
        Statement::Break { remark } => remark_on_last_line("break", remark),
        Statement::Continue { remark } => remark_on_last_line("continue", remark),
    }
}
