//! §5: expressions — every node kind the writer emits for one, the binary
//! operator a `binary` carries, and the arm a `match` holds.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::Value;

use super::patterns::pattern;
use super::statements::block;
use super::strings::string_part;
use super::types::ty;
use super::{Failure, Node, Res};
use crate::tree::{Arm, BinaryOp, Expr};

pub(super) fn expr(value: &Value, at: &str) -> Res<Expr> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let expr = match kind.as_str() {
        "int" => Expr::Int(node.integer("value")?),
        "float" => Expr::Float(node.float("value")?),
        "string" => Expr::String(node.list("parts", string_part)?),
        "bool" => Expr::Bool(node.boolean("value")?),
        // A bare identifier and a `::`-separated path are one node on the wire
        // ([grammar.md] §7), so the tree gets back what the parser would have
        // made of the same text: a name for one segment, a path for several.
        "path" => {
            let mut segments = node.strings("path")?;
            match segments.len() {
                0 => {
                    return Err(Failure::malformed(
                        &node.path("path"),
                        "a path has at least one segment",
                    ));
                }
                1 => Expr::Name(segments.remove(0)),
                _ => Expr::Path(segments),
            }
        }
        "call" => Expr::Call {
            callee: Box::new(node.node("callee", expr)?),
            type_args: node.list("type_args", ty)?,
            args: node.list("args", expr)?,
        },
        "index" => Expr::Index {
            base: Box::new(node.node("base", expr)?),
            index: Box::new(node.node("index", expr)?),
        },
        "field" => Expr::Field {
            base: Box::new(node.node("base", expr)?),
            name: node.string("name")?,
        },
        "tuple_index" => Expr::TupleIndex {
            base: Box::new(node.node("base", expr)?),
            index: u32::try_from(node.integer("index")?)
                .map_err(|_| Failure::malformed(&node.path("index"), "a tuple index is a `u32`"))?,
        },
        "try" => Expr::Try(Box::new(node.node("value", expr)?)),
        "not" => Expr::Not(Box::new(node.node("value", expr)?)),
        "neg" => Expr::Neg(Box::new(node.node("value", expr)?)),
        "borrow" => Expr::Borrow(Box::new(node.node("value", expr)?)),
        "borrow_mut" => Expr::BorrowMut(Box::new(node.node("value", expr)?)),
        "deref" => Expr::Deref(Box::new(node.node("value", expr)?)),
        "and" => Expr::And(
            Box::new(node.node("left", expr)?),
            Box::new(node.node("right", expr)?),
        ),
        "or" => Expr::Or(
            Box::new(node.node("left", expr)?),
            Box::new(node.node("right", expr)?),
        ),
        "binary" => Expr::Binary {
            op: binary_op(&mut node)?,
            left: Box::new(node.node("left", expr)?),
            right: Box::new(node.node("right", expr)?),
        },
        "cast" => Expr::Cast {
            value: Box::new(node.node("value", expr)?),
            ty: node.node("ty", ty)?,
        },
        "block" => Expr::Block(node.node("block", block)?),
        "if" => Expr::If {
            condition: Box::new(node.node("condition", expr)?),
            then: node.node("then", block)?,
            otherwise: node.optional("otherwise", expr)?.map(Box::new),
        },
        "while" => Expr::While {
            condition: Box::new(node.node("condition", expr)?),
            body: node.node("body", block)?,
        },
        "for" => Expr::For {
            pattern: node.node("pattern", pattern)?,
            iterable: Box::new(node.node("iterable", expr)?),
            body: node.node("body", block)?,
        },
        "match" => Expr::Match {
            scrutinee: Box::new(node.node("scrutinee", expr)?),
            arms: node.list("arms", arm)?,
        },
        "struct_lit" => Expr::StructLit {
            name: node.string("name")?,
            fields: node.initials("fields")?,
        },
        "error_lit" => Expr::ErrorLit {
            name: node.string("name")?,
            fields: node.initials("fields")?,
        },
        "tuple" => Expr::Tuple(node.list("items", expr)?),
        "unit" => Expr::Unit,
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not an expression"),
            ));
        }
    };

    node.finish()?;
    Ok(expr)
}

pub(super) fn binary_op(node: &mut Node<'_>) -> Res<BinaryOp> {
    let op = node.string("op")?;
    let op = match op.as_str() {
        "|" => BinaryOp::BitOr,
        "^" => BinaryOp::BitXor,
        "&" => BinaryOp::BitAnd,
        "==" => BinaryOp::Eq,
        "!=" => BinaryOp::Ne,
        "<" => BinaryOp::Lt,
        "<=" => BinaryOp::Le,
        ">" => BinaryOp::Gt,
        ">=" => BinaryOp::Ge,
        "<<" => BinaryOp::Shl,
        ">>" => BinaryOp::Shr,
        "+" => BinaryOp::Add,
        "-" => BinaryOp::Sub,
        "*" => BinaryOp::Mul,
        "/" => BinaryOp::Div,
        "%" => BinaryOp::Rem,
        other => {
            return Err(Failure::malformed(
                &node.path("op"),
                format!("`{other}` is not a binary operator"),
            ));
        }
    };
    Ok(op)
}

pub(super) fn arm(value: &Value, at: &str) -> Res<Arm> {
    let mut node = Node::of(value, at)?;
    let arm = Arm {
        pattern: node.node("pattern", pattern)?,
        value: node.node("value", expr)?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(arm)
}
