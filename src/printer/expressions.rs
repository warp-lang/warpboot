//! §5: every row of the precedence table, parenthesized exactly where a looser
//! row would otherwise be read as a tighter one, and the block forms a rule, a
//! statement, or an arm writes.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::indent;
use super::literals::{bool_text, float_text, int_text};
use super::patterns::pattern_text;
use super::remarks::remark_on_last_line;
use super::statements::block;
use super::strings::string_literal;
use super::types::ty_nested;
use crate::tree::{Arm, BinaryOp, Block, Expr};

// --- expressions -------------------------------------------------------------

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
pub(super) fn expr(value: &Expr, level: usize) -> String {
    expr_at(value, level, 0)
}

fn expr_at(value: &Expr, level: usize, parent: u8) -> String {
    let own = precedence(value);
    let text = inline_or_block(value, level);
    if own < parent {
        return format!("({text})");
    }
    text
}

fn inline_or_block(value: &Expr, level: usize) -> String {
    match value {
        Expr::Int(number) => int_text(*number),
        Expr::Float(number) => float_text(*number),
        Expr::String(parts) => string_literal(parts),
        Expr::Bool(value) => bool_text(*value),
        Expr::Name(name) => name.clone(),
        Expr::Path(segments) => segments.join("::"),
        Expr::Call {
            callee,
            type_args,
            args,
        } => {
            let mut text = expr_at(callee, level, prec::POSTFIX);
            if !type_args.is_empty() {
                let type_args: Vec<String> = type_args.iter().map(ty_nested).collect();
                text.push_str("::<");
                text.push_str(&type_args.join(", "));
                text.push('>');
            }
            text.push('(');
            text.push_str(&arguments(args, level));
            text.push(')');
            text
        }
        Expr::Index { base, index } => format!(
            "{}[{}]",
            expr_at(base, level, prec::POSTFIX),
            expr(index, level)
        ),
        Expr::Field { base, name } => {
            format!("{}.{}", expr_at(base, level, prec::POSTFIX), name)
        }
        Expr::TupleIndex { base, index } => {
            format!("{}.{}", expr_at(base, level, prec::POSTFIX), index)
        }
        Expr::Try(inner) => format!("try {}", expr_at(inner, level, prec::TRY)),
        Expr::Not(inner) => format!("!{}", expr_at(inner, level, prec::UNARY)),
        Expr::Neg(inner) => format!("-{}", expr_at(inner, level, prec::UNARY)),
        Expr::Borrow(inner) => format!("&{}", expr_at(inner, level, prec::UNARY)),
        Expr::BorrowMut(inner) => format!("&mut {}", expr_at(inner, level, prec::UNARY)),
        Expr::Deref(inner) => format!("*{}", expr_at(inner, level, prec::UNARY)),
        Expr::And(left, right) => format!(
            "{} && {}",
            expr_at(left, level, prec::AND),
            expr_at(right, level, prec::AND + 1)
        ),
        Expr::Or(left, right) => format!(
            "{} || {}",
            expr_at(left, level, prec::OR),
            expr_at(right, level, prec::OR + 1)
        ),
        Expr::Binary { op, left, right } => {
            let own = operator_precedence(*op);
            let (left_parent, right_parent) = if is_associative(*op) {
                (own, own + 1)
            } else {
                (own + 1, own + 1)
            };
            format!(
                "{} {} {}",
                expr_at(left, level, left_parent),
                operator(*op),
                expr_at(right, level, right_parent)
            )
        }
        Expr::Cast { value, ty: target } => format!(
            "{} as {}",
            expr_at(value, level, prec::CAST),
            ty_nested(target)
        ),
        Expr::Block(block) => block_text(block, level),
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            let mut text = format!("if {} {}", expr(condition, level), block(then, level));
            let mut tail: Option<&Expr> = otherwise.as_deref();
            while let Some(inner) = tail {
                match inner {
                    Expr::If {
                        condition,
                        then,
                        otherwise,
                    } => {
                        text.push_str(&format!(
                            " else if {} {}",
                            expr(condition, level),
                            block(then, level)
                        ));
                        tail = otherwise.as_deref();
                    }
                    other => {
                        text.push_str(" else ");
                        text.push_str(&block_text_of(other, level));
                        tail = None;
                    }
                }
            }
            text
        }
        Expr::While { condition, body } => {
            format!("while {} {}", expr(condition, level), block(body, level))
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => format!(
            "for {} in {} {}",
            pattern_text(pattern),
            expr(iterable, level),
            block(body, level)
        ),
        Expr::Match { scrutinee, arms } => {
            let mut text = format!("match {} {{\n", expr(scrutinee, level));
            for arm in arms {
                text.push_str(&arm_text(arm, level + 1));
                text.push('\n');
            }
            text.push_str(&indent(level));
            text.push('}');
            text
        }
        Expr::StructLit { name, fields } => {
            let init: Vec<String> = fields
                .iter()
                .map(|(name, value)| format!("{}: {}", name, expr(value, level)))
                .collect();
            format!("{} {{ {} }}", name, init.join(", "))
        }
        Expr::ErrorLit { name, fields } => {
            if fields.is_empty() {
                format!("error {}", name)
            } else {
                let init: Vec<String> = fields
                    .iter()
                    .map(|(name, value)| format!("{}: {}", name, expr(value, level)))
                    .collect();
                format!("error {} {{ {} }}", name, init.join(", "))
            }
        }
        Expr::Tuple(items) => {
            let items: Vec<String> = items.iter().map(|item| expr(item, level)).collect();
            if items.len() == 1 {
                format!("({},)", items[0])
            } else {
                format!("({})", items.join(", "))
            }
        }
        Expr::Unit => "()".to_owned(),
    }
}

fn block_text_of(value: &Expr, level: usize) -> String {
    match value {
        Expr::Block(block) => block_text(block, level),
        other => inline_or_block(other, level),
    }
}

fn block_text(value: &Block, level: usize) -> String {
    block(value, level)
}

fn arguments(args: &[Expr], level: usize) -> String {
    args.iter()
        .map(|argument| expr(argument, level))
        .collect::<Vec<_>>()
        .join(", ")
}

fn arm_text(arm: &Arm, level: usize) -> String {
    let text = format!(
        "{}{} => {}",
        indent(level),
        pattern_text(&arm.pattern),
        match &arm.value {
            Expr::Block(block) => block_text(block, level),
            other => expr(other, level),
        }
    );
    remark_on_last_line(&text, &arm.remark)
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
