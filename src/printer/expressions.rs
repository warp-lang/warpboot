//! §5: every row of the precedence table, parenthesized exactly where a looser
//! row would otherwise be read as a tighter one, and the block forms a rule, a
//! statement, or an arm writes.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::indent;
use super::literals::{bool_text, float_text, int_text};
use super::patterns::pattern_text;
use super::remarks::remark_on_last_line;
use super::spans::parenthesized;
use super::statements::block;
use super::strings::string_literal;
use super::types::ty_nested;
use super::{Printed, Step};
use crate::tree::{Arm, BinaryOp, Block, Expr};

/// The precedence of each row of §5's table; a higher number binds tighter.
mod prec {
    pub const TRY: u8 = 1;
    pub const OR: u8 = 2;
    pub const AND: u8 = 3;
    pub const BIT_OR: u8 = 4;
    pub const BIT_XOR: u8 = 5;
    pub const BIT_AND: u8 = 6;
    pub const EQUALITY: u8 = 7;
    pub const COMPARISON: u8 = 8;
    pub const SHIFT: u8 = 9;
    pub const ADDITIVE: u8 = 10;
    pub const MULTIPLICATIVE: u8 = 11;
    pub const CAST: u8 = 12;
    pub const UNARY: u8 = 13;
    pub const POSTFIX: u8 = 14;
    pub const ATOM: u8 = 15;
}

/// An expression, parenthesized when its own row binds looser than its parent's.
pub(super) fn expr(value: &Expr, level: usize) -> Printed {
    expr_at(value, level, 0)
}

fn expr_at(value: &Expr, level: usize, parent: u8) -> Printed {
    let own = precedence(value);
    let text = inline_or_block(value, level);
    if own < parent {
        return parenthesized(text);
    }
    text.mark()
}

fn inline_or_block(value: &Expr, level: usize) -> Printed {
    let mut text = Printed::new();
    match value {
        Expr::Int(number) => text.write(&int_text(*number)),
        Expr::Float(number) => text.write(&float_text(*number)),
        Expr::String(parts) => text = string_literal(parts),
        Expr::Bool(value) => text.write(&bool_text(*value)),
        Expr::Name(name) => text.write(name),
        Expr::Path(segments) => text.write(&segments.join("::")),
        Expr::Call {
            callee,
            type_args,
            args,
        } => {
            text.field("callee", expr_at(callee, level, prec::POSTFIX));
            if !type_args.is_empty() {
                text.write("::<");
                text.list("type_args", type_args, ty_nested);
                text.write(">");
            }
            text.write("(");
            text.list("args", args, |argument| expr(argument, level));
            text.write(")");
        }
        Expr::Index { base, index } => {
            text.field("base", expr_at(base, level, prec::POSTFIX));
            text.write("[");
            text.field("index", expr(index, level));
            text.write("]");
        }
        Expr::Field { base, name } => {
            text.field("base", expr_at(base, level, prec::POSTFIX));
            text.write(".");
            text.write(name);
        }
        Expr::TupleIndex { base, index } => {
            text.field("base", expr_at(base, level, prec::POSTFIX));
            text.write(".");
            text.write(&index.to_string());
        }
        Expr::Try(inner) => {
            text.write("try ");
            text.field("value", expr_at(inner, level, prec::TRY));
        }
        Expr::Not(inner) => {
            text.write("!");
            text.field("value", expr_at(inner, level, prec::UNARY));
        }
        Expr::Neg(inner) => {
            text.write("-");
            text.field("value", expr_at(inner, level, prec::UNARY));
        }
        Expr::Borrow(inner) => {
            text.write("&");
            text.field("value", expr_at(inner, level, prec::UNARY));
        }
        Expr::BorrowMut(inner) => {
            text.write("&mut ");
            text.field("value", expr_at(inner, level, prec::UNARY));
        }
        Expr::Deref(inner) => {
            text.write("*");
            text.field("value", expr_at(inner, level, prec::UNARY));
        }
        Expr::And(left, right) => {
            text.field("left", expr_at(left, level, prec::AND));
            text.write(" && ");
            text.field("right", expr_at(right, level, prec::AND + 1));
        }
        Expr::Or(left, right) => {
            text.field("left", expr_at(left, level, prec::OR));
            text.write(" || ");
            text.field("right", expr_at(right, level, prec::OR + 1));
        }
        Expr::Binary { op, left, right } => {
            let own = operator_precedence(*op);
            let (left_parent, right_parent) = if is_associative(*op) {
                (own, own + 1)
            } else {
                (own + 1, own + 1)
            };
            text.field("left", expr_at(left, level, left_parent));
            text.write(" ");
            text.write(operator(*op));
            text.write(" ");
            text.field("right", expr_at(right, level, right_parent));
        }
        Expr::Cast { value, ty: target } => {
            text.field("value", expr_at(value, level, prec::CAST));
            text.write(" as ");
            text.field("ty", ty_nested(target));
        }
        Expr::Block(value) => text.field("block", block_text(value, level)),
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            text.write("if ");
            text.field("condition", expr(condition, level));
            text.write(" ");
            text.field("then", block(then, level));
            let mut prefix: Vec<Step> = Vec::new();
            let mut tail: Option<&Expr> = otherwise.as_deref();
            while let Some(inner) = tail {
                match inner {
                    Expr::If {
                        condition,
                        then,
                        otherwise,
                    } => {
                        prefix.push(Step::field("otherwise"));
                        text.write(" else if ");
                        text.at(&path(&prefix, "condition"), expr(condition, level));
                        text.write(" ");
                        text.at(&path(&prefix, "then"), block(then, level));
                        tail = otherwise.as_deref();
                    }
                    other => {
                        let value = block_text_of(other, level);
                        text.write(" else ");
                        text.at(&path(&prefix, "otherwise"), value);
                        tail = None;
                    }
                }
            }
        }
        Expr::While { condition, body } => {
            text.write("while ");
            text.field("condition", expr(condition, level));
            text.write(" ");
            text.field("body", block(body, level));
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => {
            text.write("for ");
            text.field("pattern", pattern_text(pattern));
            text.write(" in ");
            text.field("iterable", expr(iterable, level));
            text.write(" ");
            text.field("body", block(body, level));
        }
        Expr::Match { scrutinee, arms } => {
            text.write("match ");
            text.field("scrutinee", expr(scrutinee, level));
            text.write(" {\n");
            for (at, arm) in arms.iter().enumerate() {
                text.at(
                    &[Step::field("arms"), Step::index(at)],
                    arm_text(arm, level + 1),
                );
                text.write("\n");
            }
            text.write(&indent(level));
            text.write("}");
        }
        Expr::StructLit { name, fields } => {
            text.write(name);
            text.write(" { ");
            text.list("fields", fields, |(field, value)| {
                initial_text(field, value, level)
            });
            text.write(" }");
        }
        Expr::ErrorLit { name, fields } => {
            text.write("error ");
            text.write(name);
            if !fields.is_empty() {
                text.write(" { ");
                text.list("fields", fields, |(field, value)| {
                    initial_text(field, value, level)
                });
                text.write(" }");
            }
        }
        Expr::Tuple(items) => {
            text.write("(");
            text.list("items", items, |item| expr(item, level));
            if items.len() == 1 {
                text.write(",");
            }
            text.write(")");
        }
        Expr::Unit => text.write("()"),
    }
    text
}

/// A field's name and the expression it is set to, one initializer of a struct
/// or error literal.
fn initial_text(field: &str, value: &Expr, level: usize) -> Printed {
    let mut text = Printed::new();
    text.write(field);
    text.write(": ");
    text.field("value", expr(value, level));
    text.mark()
}

fn path(prefix: &[Step], field: &'static str) -> Vec<Step> {
    let mut path = prefix.to_vec();
    path.push(Step::field(field));
    path
}

fn block_text_of(value: &Expr, level: usize) -> Printed {
    match value {
        Expr::Block(block) => {
            let mut text = Printed::new();
            text.field("block", block_text(block, level));
            text.mark()
        }
        other => inline_or_block(other, level).mark(),
    }
}

fn block_text(value: &Block, level: usize) -> Printed {
    block(value, level)
}

fn arm_text(arm: &Arm, level: usize) -> Printed {
    let mut text = Printed::new();
    text.write(&indent(level));
    text.field("pattern", pattern_text(&arm.pattern));
    text.write(" => ");
    text.field("value", block_text_of(&arm.value, level));
    remark_on_last_line(text, &arm.remark).mark()
}

fn precedence(value: &Expr) -> u8 {
    match value {
        Expr::Try(_) => prec::TRY,
        Expr::Or(..) => prec::OR,
        Expr::And(..) => prec::AND,
        Expr::Binary { op, .. } => operator_precedence(*op),
        Expr::Cast { .. } => prec::CAST,
        Expr::Not(_) | Expr::Neg(_) | Expr::Borrow(_) | Expr::BorrowMut(_) | Expr::Deref(_) => {
            prec::UNARY
        }
        Expr::Call { .. } | Expr::Index { .. } | Expr::Field { .. } | Expr::TupleIndex { .. } => {
            prec::POSTFIX
        }
        _ => prec::ATOM,
    }
}

fn operator_precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::BitOr => prec::BIT_OR,
        BinaryOp::BitXor => prec::BIT_XOR,
        BinaryOp::BitAnd => prec::BIT_AND,
        BinaryOp::Eq | BinaryOp::Ne => prec::EQUALITY,
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => prec::COMPARISON,
        BinaryOp::Shl | BinaryOp::Shr => prec::SHIFT,
        BinaryOp::Add | BinaryOp::Sub => prec::ADDITIVE,
        BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => prec::MULTIPLICATIVE,
    }
}

fn is_associative(op: BinaryOp) -> bool {
    !matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

fn operator(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
        BinaryOp::BitAnd => "&",
        BinaryOp::Eq => "==",
        BinaryOp::Ne => "!=",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "<=",
        BinaryOp::Gt => ">",
        BinaryOp::Ge => ">=",
        BinaryOp::Shl => "<<",
        BinaryOp::Shr => ">>",
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
        BinaryOp::Rem => "%",
    }
}
