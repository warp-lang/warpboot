//! §4: blocks and statements — a `let`, an assignment, a discarded expression, a
//! `return`, `break`, and `continue`.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::expressions::expr;
use super::indent;
use super::remarks::remark_on_last_line;
use super::types::ty as ty_text;
use super::{Printed, Step};
use crate::tree::{Block, Statement};

/// A block, with its opening brace first and its closing brace at `level`.
pub(super) fn block(block: &Block, level: usize) -> Printed {
    let mut out = Printed::new();
    out.write("{\n");
    for (at, statement) in block.statements.iter().enumerate() {
        out.write(&indent(level + 1));
        out.at(
            &[Step::field("statements"), Step::index(at)],
            statement_text(statement, level + 1),
        );
        out.write("\n");
    }
    if let Some(value) = &block.value {
        out.write(&indent(level + 1));
        let text = remark_on_last_line(expr(value, level + 1), &block.value_remark);
        out.field("value", text);
        out.write("\n");
    }
    out.write(&indent(level));
    out.write("}");
    if let Some(remark) = &block.remark {
        out.write(" // ");
        out.write(remark);
    }
    out.mark()
}

fn statement_text(statement: &Statement, level: usize) -> Printed {
    let text = match statement {
        Statement::Let(binding) => {
            let mut text = Printed::new();
            text.write("let ");
            if binding.mutable {
                text.write("mut ");
            }
            text.write(&binding.name);
            if let Some(ty) = &binding.ty {
                text.write(": ");
                text.field("ty", ty_text(ty));
            }
            text.write(" = ");
            text.field("value", expr(&binding.value, level));
            remark_on_last_line(text, &binding.remark)
        }
        Statement::Assign {
            target,
            value,
            remark,
        } => {
            let mut text = Printed::new();
            text.field("target", expr(target, level));
            text.write(" = ");
            text.field("value", expr(value, level));
            remark_on_last_line(text, remark)
        }
        Statement::Expr { value, remark } => {
            let mut text = Printed::new();
            text.field("value", expr(value, level));
            remark_on_last_line(text, remark)
        }
        Statement::Return { value, remark } => {
            let mut text = Printed::new();
            match value {
                Some(value) => {
                    text.write("return ");
                    text.field("value", expr(value, level));
                }
                None => text.write("return"),
            }
            remark_on_last_line(text, remark)
        }
        Statement::Break { remark } => {
            let mut text = Printed::new();
            text.write("break");
            remark_on_last_line(text, remark)
        }
        Statement::Continue { remark } => {
            let mut text = Printed::new();
            text.write("continue");
            remark_on_last_line(text, remark)
        }
    };
    text.mark()
}
