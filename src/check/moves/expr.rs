//! The type an expression has, and every position inside it walked.
//!
//! This is the minimum the copy/move table needs and no more. It is
//! [`calls`](crate::check::calls)'s model read through the same
//! [`lower`](crate::check::calls::lower), so the two cannot disagree about a
//! written type, and it answers `None` wherever that model does not reach: a
//! field through a reference, an index, `.len`, a `try`, an expression whose
//! branches answer differently, a call this module does not declare. A `None` is
//! never a move — the caller reads it as a place left holding its value, which is
//! what keeps this pass from reporting a move it cannot see.
//!
//! Two shapes have an answer the calls model does not, and both are §2's
//! sentence rather than this file's invention: a string literal is a `&String`,
//! because a literal names program data ([decision 0020]), and a struct or error
//! literal is a value of the declaration it names, so a `let` bound to one is a
//! movable place. Both are what makes `let a = "x"; let b = a` a copy and `let a =
//! Header { … }; let b = a` a move, which is the difference §2 draws.
//!
//! [decision 0020]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0020-a-string-literal-borrows-a-string.md

use crate::printer::Step;
use crate::tree::{BinaryOp, Block, Expr, Prim, StringPart};
use crate::types::Type;

use super::place;
use super::walk::{block, read, value};
use super::{Ctx, below};

pub(super) fn type_of(
    ctx: &mut Ctx,
    expr: &Expr,
    path: &[Step],
    expected: Option<&Type>,
) -> Option<Type> {
    match expr {
        Expr::Int(_) => Some(integer(expected)),
        Expr::Float(_) => Some(Type::Prim(Prim::F64)),
        Expr::Bool(_) => Some(Type::Prim(Prim::Bool)),
        Expr::Unit => Some(Type::Unit),
        Expr::String(parts) => {
            for (at, part) in parts.iter().enumerate() {
                if let StringPart::Expr(inner) = part {
                    let at = below(
                        path,
                        &[Step::field("parts"), Step::index(at), Step::field("expr")],
                    );
                    read(ctx, inner, &at);
                }
            }
            Some(Type::Ref {
                lifetime: None,
                ty: Box::new(Type::Prim(Prim::String)),
            })
        }
        Expr::Name(name) => ctx.table().value(name),
        Expr::Path(segments) => match segments.as_slice() {
            [name] => ctx.table().value(name),
            _ => None,
        },
        Expr::Call { callee, args, .. } => call(ctx, callee, args, path),
        Expr::Binary { op, left, right } => binary(ctx, *op, left, right, path),
        Expr::And(left, right) | Expr::Or(left, right) => {
            value(ctx, left, &below(path, &[Step::field("left")]), None);
            value(ctx, right, &below(path, &[Step::field("right")]), None);
            Some(Type::Prim(Prim::Bool))
        }
        Expr::Not(inner) => {
            let found = value(ctx, inner, &below(path, &[Step::field("value")]), None);
            match found {
                Some(Type::Prim(Prim::Bool | Prim::Int | Prim::U32)) => found,
                _ => None,
            }
        }
        Expr::Neg(inner) => {
            let found = value(ctx, inner, &below(path, &[Step::field("value")]), None);
            match found {
                Some(Type::Prim(Prim::Int | Prim::U32 | Prim::F64)) => found,
                _ => None,
            }
        }
        Expr::Borrow(inner) => {
            let referent = read(ctx, inner, &below(path, &[Step::field("value")]))?;
            Some(Type::Ref {
                lifetime: None,
                ty: Box::new(referent),
            })
        }
        Expr::BorrowMut(inner) => {
            let referent = read(ctx, inner, &below(path, &[Step::field("value")]))?;
            Some(Type::RefMut {
                lifetime: None,
                ty: Box::new(referent),
            })
        }
        Expr::Deref(inner) => {
            let reference = read(ctx, inner, &below(path, &[Step::field("value")]))?;
            reference.referent().cloned()
        }
        Expr::Cast { value: inner, ty } => {
            value(ctx, inner, &below(path, &[Step::field("value")]), None);
            Some(place::written(ctx, ty))
        }
        Expr::Tuple(items) => tuple(ctx, items, path, expected),
        Expr::Block(body) => block(ctx, body, &below(path, &[Step::field("block")]), None),
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            branches(ctx, condition, then, otherwise.as_deref(), path);
            None
        }
        Expr::While { condition, body } => {
            let condition_path = below(path, &[Step::field("condition")]);
            value(
                ctx,
                condition,
                &condition_path,
                Some(&Type::Prim(Prim::Bool)),
            );

            let before = ctx.snapshot();
            block(ctx, body, &below(path, &[Step::field("body")]), None);
            let after = ctx.snapshot();
            ctx.restore(&before);
            ctx.merge(&[before, after]);
            None
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => {
            read(ctx, iterable, &below(path, &[Step::field("iterable")]));

            let before = ctx.snapshot();
            ctx.push_scope();
            ctx.bind_pattern(pattern);
            block(ctx, body, &below(path, &[Step::field("body")]), None);
            ctx.pop_scope();
            let after = ctx.snapshot();
            ctx.restore(&before);
            ctx.merge(&[before, after]);
            None
        }
        Expr::Match { scrutinee, arms } => {
            read(ctx, scrutinee, &below(path, &[Step::field("scrutinee")]));

            let before = ctx.snapshot();
            let mut arriving = vec![before.clone()];
            for (at, arm) in arms.iter().enumerate() {
                ctx.restore(&before);
                ctx.push_scope();
                ctx.bind_pattern(&arm.pattern);

                let arm_path = below(
                    path,
                    &[Step::field("arms"), Step::index(at), Step::field("value")],
                );
                match &arm.value {
                    Expr::Block(body) => {
                        block(ctx, body, &arm_path, None);
                    }
                    other => {
                        value(ctx, other, &arm_path, None);
                    }
                }

                ctx.pop_scope();
                arriving.push(ctx.snapshot());
            }

            ctx.restore(&before);
            ctx.merge(&arriving);
            None
        }
        Expr::Index { base, index } => {
            read(ctx, base, &below(path, &[Step::field("base")]));
            value(ctx, index, &below(path, &[Step::field("index")]), None);
            None
        }
        Expr::Field { base, .. } | Expr::TupleIndex { base, .. } => {
            read(ctx, base, &below(path, &[Step::field("base")]));
            None
        }
        Expr::Try(inner) => {
            value(ctx, inner, &below(path, &[Step::field("value")]), None);
            None
        }
        Expr::StructLit { name, fields } | Expr::ErrorLit { name, fields } => {
            literal_fields(ctx, fields, path);
            Some(place::literal(ctx, name))
        }
    }
}

/// A call: the callee is read, the arguments are produced, and the type is the
/// callee's return.
///
/// `clone`'s one argument is the exception, and §6 is why: both of this pass's
/// codes offer `clone(…)` as their fix, and a fix that moved the value it copies
/// would leave the fixed program refused. §2 defines `clone` as a deep copy of a
/// movable value, so the argument is a read.
fn call(ctx: &mut Ctx, callee: &Expr, args: &[Expr], path: &[Step]) -> Option<Type> {
    let found = read(ctx, callee, &below(path, &[Step::field("callee")]));
    let copies = args.len() == 1 && name_of(callee) == Some("clone");

    for (at, arg) in args.iter().enumerate() {
        let at = below(path, &[Step::field("args"), Step::index(at)]);
        if copies {
            read(ctx, arg, &at);
        } else {
            value(ctx, arg, &at, None);
        }
    }

    if let Some(Type::Fn { returns, .. }) = found {
        return Some(*returns);
    }

    ctx.table().returns(name_of(callee)?)
}

/// A binary operator: both operands are produced, and a comparison answers `Bool`.
fn binary(ctx: &mut Ctx, op: BinaryOp, left: &Expr, right: &Expr, path: &[Step]) -> Option<Type> {
    let found = value(ctx, left, &below(path, &[Step::field("left")]), None);
    value(ctx, right, &below(path, &[Step::field("right")]), None);

    if matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    ) {
        return Some(Type::Prim(Prim::Bool));
    }

    found
}

/// An `if`, whose sides are walked from the state before it and joined after it.
fn branches(
    ctx: &mut Ctx,
    condition: &Expr,
    then: &Block,
    otherwise: Option<&Expr>,
    path: &[Step],
) {
    value(
        ctx,
        condition,
        &below(path, &[Step::field("condition")]),
        Some(&Type::Prim(Prim::Bool)),
    );

    let before = ctx.snapshot();

    block(ctx, then, &below(path, &[Step::field("then")]), None);
    let after_then = ctx.snapshot();

    ctx.restore(&before);
    match otherwise {
        Some(Expr::Block(body)) => {
            block(ctx, body, &below(path, &[Step::field("otherwise")]), None);
        }
        Some(other) => {
            value(ctx, other, &below(path, &[Step::field("otherwise")]), None);
        }
        None => {}
    }
    let after_otherwise = ctx.snapshot();

    ctx.merge(&[before, after_then, after_otherwise]);
}

/// A tuple, its members typed by the member types a position writes.
fn tuple(ctx: &mut Ctx, items: &[Expr], path: &[Step], expected: Option<&Type>) -> Option<Type> {
    let written = match expected {
        Some(Type::Tuple(members)) if members.len() == items.len() => Some(members.clone()),
        _ => None,
    };

    let mut members = Vec::with_capacity(items.len());
    let mut known = true;
    for (position, item) in items.iter().enumerate() {
        let at = below(path, &[Step::field("items"), Step::index(position)]);
        let member = value(
            ctx,
            item,
            &at,
            written.as_ref().map(|written| &written[position]),
        );
        if let Some(member) = &member {
            members.push(member.clone());
        }
        known &= member.is_some();
    }

    known.then_some(Type::Tuple(members))
}

/// A struct or error literal's field values, each a position a value is produced
/// in.
fn literal_fields(ctx: &mut Ctx, fields: &[(String, Expr)], path: &[Step]) {
    for (at, (_, expr)) in fields.iter().enumerate() {
        let at = below(
            path,
            &[Step::field("fields"), Step::index(at), Step::field("value")],
        );
        value(ctx, expr, &at, None);
    }
}

/// An integer literal's type: the one the position writes, or §8's `Int`.
fn integer(expected: Option<&Type>) -> Type {
    match expected {
        Some(Type::Prim(prim @ (Prim::Int | Prim::U32 | Prim::F64))) => Type::Prim(*prim),
        _ => Type::Prim(Prim::Int),
    }
}

/// The name a callee is, when it is a one-segment path.
fn name_of(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name(name) => Some(name),
        Expr::Path(segments) => match segments.as_slice() {
            [name] => Some(name),
            _ => None,
        },
        _ => None,
    }
}
