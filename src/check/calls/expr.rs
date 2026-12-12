//! What an expression's type is, for the positions `E0101` compares.
//!
//! This is the typing the two codes need and no more, and the `None` is part of
//! the interface: [`type_of`] answers `None` wherever the model does not reach
//! yet — a place (`.len`, a field, an index), a `try`, a literal of a type the
//! source does not write, a signature that names a type parameter — and a caller
//! that gets `None` reports nothing. A position is never guessed at, so nothing
//! here can produce a diagnostic the specification would not.
//!
//! [`type_of`] is a value's own type, where no position requires one. [`type_in`]
//! is a value in a position, where the position's written type fixes what the
//! value is: it is the difference between an integer literal's default `Int`
//! (§8) and the `U32` a `let` annotation gives it (§7), and it is what makes
//! `WARP-E0203 literal-out-of-range` a question at all ([`literals`]).
//!
//! What is typed, and by which section:
//!
//! - a float literal is `F64` and a `Bool` literal is `Bool` (§7 and §2), and
//!   `()` is the unit type (§2); an integer literal is untyped until a position
//!   fixes it, which is §7's rule and [`type_in`]'s job, so it is `None` here;
//! - a string literal is `&String`, or `String` when it interpolates ([decision
//!   0020]): §7 fixes that from the literal's text, so no position decides it;
//! - a name is what it is bound to — a parameter, a `let`, a `for` binding, an
//!   arm's field — or an item of this module: a function's `fn` type (§3) or a
//!   constant's declared type, through [`super::Index`];
//! - a reference is `&T` or `&mut T` and a dereference is the referent (§3,
//!   [decision 0018]);
//! - a cast is the type it writes, which is one atom (§7);
//! - arithmetic and bitwise operators are between values of one type and yield
//!   it, a comparison yields `Bool` (§7), and `!` is `Bool` or `Int`/`U32`'s
//!   complement (§7);
//! - a block is the type of its value, and a tuple is its members' (§3).
//!
//! Everything else — `if`, `while`, `for`, `match`, a struct or error literal,
//! an index, a field — is walked for the diagnostics inside it and answers
//! `None`: its type needs the place model (warpboot#83) or exhaustiveness
//! (warpboot#92). An `if` and a `while` still check their condition, which is
//! the condition position §3 names, and a `for` and a `match` still type the
//! pattern they hold against the value it matches, which is §6's rule and
//! [`patterns`]'s work; the names a pattern binds are then what the body is
//! checked in.
//!
//! [decision 0018]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0018-a-dereference-denotes-the-referent.md

use crate::printer::Step;
use crate::tree::{BinaryOp, Expr, Prim, StringPart};
use crate::types::Type;

use super::walk;
use super::{Ctx, effects, literals, lower, patterns};

/// The type `value` has, or `None` when this model does not know it.
///
/// `path` is where the node sits in the item's printed form, which is what a
/// diagnostic about it spans; the walk descends into every child so a call or a
/// mismatch anywhere inside it is found.
pub(super) fn type_of(ctx: &mut Ctx, value: &Expr, path: &[Step]) -> Option<Type> {
    match value {
        Expr::Int(_) => None,
        Expr::Float(_) => Some(Type::Prim(Prim::F64)),
        Expr::Bool(_) => Some(Type::Prim(Prim::Bool)),
        Expr::Unit => Some(Type::Unit),
        Expr::String(parts) => {
            let mut interpolated = false;
            for (at, part) in parts.iter().enumerate() {
                if let StringPart::Expr(inner) = part {
                    interpolated = true;
                    let inner_path = below(
                        path,
                        &[Step::field("parts"), Step::index(at), Step::field("expr")],
                    );
                    type_of(ctx, inner, &inner_path);
                }
            }
            Some(string(interpolated))
        }
        Expr::Name(name) => ctx.lookup(name),
        Expr::Path(segments) => match segments.as_slice() {
            [name] => ctx.lookup(name),
            _ => None,
        },
        Expr::Call { callee, args, .. } => call(ctx, callee, args, path),
        Expr::Binary { op, left, right } => binary(ctx, *op, left, right, path),
        Expr::And(left, right) | Expr::Or(left, right) => {
            let left = type_of(ctx, left, &below(path, &[Step::field("left")]));
            let right = type_of(ctx, right, &below(path, &[Step::field("right")]));
            both(&left, &right, &Type::Prim(Prim::Bool))
        }
        Expr::Not(inner) => {
            let inner = type_of(ctx, inner, &below(path, &[Step::field("value")]));
            match inner {
                Some(Type::Prim(Prim::Bool | Prim::Int | Prim::U32)) => inner,
                _ => None,
            }
        }
        Expr::Neg(inner) => {
            let inner = type_of(ctx, inner, &below(path, &[Step::field("value")]));
            match &inner {
                Some(ty) if lower::number(ty).is_some() => inner,
                _ => None,
            }
        }
        Expr::Borrow(inner) => {
            let inner = type_of(ctx, inner, &below(path, &[Step::field("value")]))?;
            Some(Type::Ref {
                lifetime: None,
                ty: Box::new(inner),
            })
        }
        Expr::BorrowMut(inner) => {
            let inner = type_of(ctx, inner, &below(path, &[Step::field("value")]))?;
            Some(Type::RefMut {
                lifetime: None,
                ty: Box::new(inner),
            })
        }
        Expr::Deref(inner) => {
            let inner = type_of(ctx, inner, &below(path, &[Step::field("value")]))?;
            inner.referent().cloned()
        }
        Expr::Cast { value, ty } => {
            type_of(ctx, value, &below(path, &[Step::field("value")]));
            Some(lower::ty(ty, ctx.module(), &ctx.params))
        }
        Expr::Tuple(items) => tuple(ctx, items, path, None),
        Expr::Block(block) => walk::block(ctx, block, &below(path, &[Step::field("block")]), None),
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            condition_position(ctx, condition, &below(path, &[Step::field("condition")]));
            walk::block(ctx, then, &below(path, &[Step::field("then")]), None);
            if let Some(otherwise) = otherwise {
                otherwise_chain(ctx, otherwise, &below(path, &[Step::field("otherwise")]));
            }
            None
        }
        Expr::While { condition, body } => {
            condition_position(ctx, condition, &below(path, &[Step::field("condition")]));
            walk::block(ctx, body, &below(path, &[Step::field("body")]), None);
            None
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => {
            let found = type_of(ctx, iterable, &below(path, &[Step::field("iterable")]));
            let element = found.as_ref().and_then(patterns::element);
            ctx.push_scope();
            patterns::typed(
                ctx,
                pattern,
                element.as_ref(),
                &below(path, &[Step::field("pattern")]),
            );
            walk::block(ctx, body, &below(path, &[Step::field("body")]), None);
            ctx.pop_scope();
            None
        }
        Expr::Match { scrutinee, arms } => {
            let found = type_of(ctx, scrutinee, &below(path, &[Step::field("scrutinee")]));
            for (at, arm) in arms.iter().enumerate() {
                let arm_path = below(path, &[Step::field("arms"), Step::index(at)]);
                ctx.push_scope();
                patterns::typed(
                    ctx,
                    &arm.pattern,
                    found.as_ref(),
                    &below(&arm_path, &[Step::field("pattern")]),
                );
                match &arm.value {
                    Expr::Block(block) => {
                        walk::block(ctx, block, &below(&arm_path, &[Step::field("value")]), None);
                    }
                    other => {
                        type_of(ctx, other, &below(&arm_path, &[Step::field("value")]));
                    }
                }
                ctx.pop_scope();
            }
            None
        }
        Expr::Index { base, index } => {
            type_of(ctx, base, &below(path, &[Step::field("base")]));
            type_of(ctx, index, &below(path, &[Step::field("index")]));
            None
        }
        Expr::Field { base, .. } | Expr::TupleIndex { base, .. } => {
            type_of(ctx, base, &below(path, &[Step::field("base")]));
            None
        }
        Expr::Try(inner) => {
            type_of(ctx, inner, &below(path, &[Step::field("value")]));
            None
        }
        Expr::StructLit { fields, .. } | Expr::ErrorLit { fields, .. } => {
            for (at, (_, value)) in fields.iter().enumerate() {
                let field_path = below(
                    path,
                    &[Step::field("fields"), Step::index(at), Step::field("value")],
                );
                type_of(ctx, value, &field_path);
            }
            None
        }
    }
}

/// The type of a string literal: `&String`, or `String` when it interpolates.
///
/// §7 and [decision 0020] fix this from the literal's own text rather than from
/// its position: a literal whose text is in the source is a shared borrow of a
/// `String` the program's data holds, so a position that requires `String` is
/// `E0101` and nothing reads it as bytes to copy; a literal with interpolation
/// builds its text from values that exist only at run time, so it is construction
/// and an owned `String`. No position decides either, which is why this is
/// [`type_of`]'s answer and not [`type_in`]'s.
///
/// [decision 0020]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0020-a-string-literal-borrows-a-string.md
fn string(interpolated: bool) -> Type {
    let owned = Type::Prim(Prim::String);

    if interpolated {
        owned
    } else {
        Type::Ref {
            lifetime: None,
            ty: Box::new(owned),
        }
    }
}

/// The type a value has in a position that requires `expected` (§3, §7, §8).
///
/// A position is where the source writes the type the value must have: a `let`
/// annotation, a call's argument through its parameter, a returned value, and a
/// condition (which is `Bool`, so an integer literal there is the `Int` §8
/// defaults to and `E0101` reports the condition). `None` is a position that
/// writes no type — a `let` with no annotation — where §8 infers the value's
/// own: `let x = 1` is an `Int`.
///
/// Only three shapes answer differently from [`type_of`], because only they are
/// what a written type can fix:
///
/// - an integer literal takes the type the position requires, or `Int` when it
///   requires none, and is `WARP-E0203`'s question when it does not fit
///   ([`literals`]). `-1` is such a literal: its sign is part of the value, so
///   `let n: U32 = -1` is one that does not fit, not a negation of one that does;
/// - a tuple's members take the member types the position writes, so `let t:
///   (U32, U32) = (1, 2)` is two `U32`s rather than two `Int`s and no `E0101`;
/// - a reference's referent takes the referent the position writes, so `let r:
///   &U32 = &1` is a `&U32`.
///
/// Everything else is its own type. A binary operator is not a position for its
/// operands ([warp#245]), and a cast's value is not one: §7's conversion whose
/// value is out of range aborts at run time rather than refusing the program. A
/// block, an `if` and a `match` are their own type (warpboot#92), so a literal
/// directly inside one is not fixed by the position around it; the block that is
/// a function's body is, because [`super::check`] hands it the return type.
///
/// [warp#245]: https://github.com/warp-lang/warp/issues/245
pub(super) fn type_in(
    ctx: &mut Ctx,
    value: &Expr,
    path: &[Step],
    expected: Option<&Type>,
) -> Option<Type> {
    match value {
        Expr::Int(_) => literals::integer(ctx, value, path, expected),
        Expr::Neg(inner) if matches!(inner.as_ref(), Expr::Int(_)) => {
            literals::integer(ctx, value, path, expected)
        }
        Expr::Tuple(items) => tuple(ctx, items, path, expected),
        Expr::Borrow(inner) => reference(ctx, value, inner, path, expected),
        Expr::BorrowMut(inner) => reference(ctx, value, inner, path, expected),
        _ => type_of(ctx, value, path),
    }
}

/// A tuple, its members typed by the member types `expected` writes.
///
/// A tuple whose written type has another arity is not a context for its
/// members, and the whole tuple is what `E0101` compares.
fn tuple(ctx: &mut Ctx, items: &[Expr], path: &[Step], expected: Option<&Type>) -> Option<Type> {
    let written = match expected {
        Some(Type::Tuple(members)) if members.len() == items.len() => Some(members),
        _ => None,
    };

    let mut members = Vec::with_capacity(items.len());
    for (at, item) in items.iter().enumerate() {
        let at_path = below(path, &[Step::field("items"), Step::index(at)]);
        let member = match written {
            Some(written) => type_in(ctx, item, &at_path, Some(&written[at]))?,
            None => type_in(ctx, item, &at_path, None)?,
        };
        members.push(member);
    }

    Some(Type::Tuple(members))
}

/// A `&value` or a `&mut value`, typed from the reference a position writes.
///
/// A position that writes no reference, or writes the other kind, is not this
/// value's context: a shared borrow where an exclusive one is required is
/// `E0101`'s comparison to make, and the node is its own type ([`type_of`]).
fn reference(
    ctx: &mut Ctx,
    value: &Expr,
    inner: &Expr,
    path: &[Step],
    expected: Option<&Type>,
) -> Option<Type> {
    let referent = match (value, expected) {
        (Expr::Borrow(_), Some(Type::Ref { ty, .. }))
        | (Expr::BorrowMut(_), Some(Type::RefMut { ty, .. })) => Some(ty.as_ref()),
        _ => None,
    };
    let Some(referent) = referent else {
        return type_of(ctx, value, path);
    };

    let inner = type_in(
        ctx,
        inner,
        &below(path, &[Step::field("value")]),
        Some(referent),
    )?;
    Some(match value {
        Expr::BorrowMut(_) => Type::RefMut {
            lifetime: None,
            ty: Box::new(inner),
        },
        _ => Type::Ref {
            lifetime: None,
            ty: Box::new(inner),
        },
    })
}

/// A call: the count first, then each argument, then what the callee returns.
///
/// The effects come before any of that: §9's subset rule is about the callee's
/// signature and not about its types, so a call whose callee this module declares
/// is judged whether or not the model can type it ([`effects`]).
fn call(ctx: &mut Ctx, callee: &Expr, args: &[Expr], path: &[Step]) -> Option<Type> {
    effects::check(ctx, callee, path);

    let callee_path = below(path, &[Step::field("callee")]);
    let found = type_of(ctx, callee, &callee_path);
    let Some(Type::Fn { params, returns }) = found else {
        for (at, arg) in args.iter().enumerate() {
            type_in(ctx, arg, &argument(path, at), None);
        }
        return None;
    };

    let takes = params.len();
    if takes != args.len() {
        if let Some((id, _)) = ctx.callee(callee) {
            let id = id.to_owned();
            ctx.argument_count(&id, args.len(), takes, path);
        }
        for (at, arg) in args.iter().enumerate() {
            type_in(ctx, arg, &argument(path, at), None);
        }
        return None;
    }

    for (at, (arg, expected)) in args.iter().zip(params.iter()).enumerate() {
        let found = type_in(ctx, arg, &argument(path, at), Some(expected));
        ctx.compare(found.as_ref(), expected, &argument(path, at));
    }

    if lower::mentions_param(&returns) {
        return None;
    }
    Some((*returns).clone())
}

/// A binary operator: the operands against each other, then the operator's type.
fn binary(ctx: &mut Ctx, op: BinaryOp, left: &Expr, right: &Expr, path: &[Step]) -> Option<Type> {
    let left_path = below(path, &[Step::field("left")]);
    let right_path = below(path, &[Step::field("right")]);
    let found_left = type_of(ctx, left, &left_path);
    let found_right = type_of(ctx, right, &right_path);

    if is_comparison(op) {
        if let (Some(found_left), Some(found_right)) = (&found_left, &found_right) {
            ctx.compare(Some(found_right), found_left, &right_path);
        }
        return Some(Type::Prim(Prim::Bool));
    }

    let domain: fn(&Type) -> bool = if is_bitwise(op) { bitwise } else { numeric };

    match (&found_left, &found_right) {
        (Some(found_left), Some(found_right)) => {
            if !domain(found_left) || !domain(found_right) {
                return None;
            }
            ctx.compare(Some(found_right), found_left, &right_path);
            Some(found_left.clone())
        }
        (Some(found), None) | (None, Some(found)) => {
            if domain(found) {
                Some(found.clone())
            } else {
                None
            }
        }
        (None, None) => None,
    }
}

/// Whether both operands are `Bool`, which is the only type `&&` and `||` take.
fn both(left: &Option<Type>, right: &Option<Type>, wanted: &Type) -> Option<Type> {
    match (left, right) {
        (Some(left), Some(right)) if left == wanted && right == wanted => Some(wanted.clone()),
        _ => None,
    }
}

/// The condition position: `Bool`, and nothing else (R9, §7).
fn condition_position(ctx: &mut Ctx, condition: &Expr, path: &[Step]) {
    let found = type_in(ctx, condition, path, Some(&Type::Prim(Prim::Bool)));
    ctx.compare(found.as_ref(), &Type::Prim(Prim::Bool), path);
}

/// An `else` that is an `if`, a block, or anything else, walked in place.
///
/// The printer writes an `else if` chain as a chain of `otherwise` nodes, and a
/// final `else { … }` as a block expression whose own block hangs below it, so
/// the path follows the same spelling.
fn otherwise_chain(ctx: &mut Ctx, value: &Expr, path: &[Step]) {
    match value {
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            condition_position(ctx, condition, &below(path, &[Step::field("condition")]));
            walk::block(ctx, then, &below(path, &[Step::field("then")]), None);
            if let Some(otherwise) = otherwise {
                otherwise_chain(ctx, otherwise, &below(path, &[Step::field("otherwise")]));
            }
        }
        Expr::Block(block) => {
            walk::block(ctx, block, &below(path, &[Step::field("block")]), None);
        }
        other => {
            type_of(ctx, other, path);
        }
    }
}

/// Whether a primitive type is in §7's arithmetic domain.
fn numeric(value: &Type) -> bool {
    lower::number(value).is_some()
}

/// Whether a primitive type is in §7's bitwise domain: `Int` and `U32`.
fn bitwise(value: &Type) -> bool {
    matches!(value, Type::Prim(Prim::Int | Prim::U32))
}

fn is_comparison(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

fn is_bitwise(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::BitOr | BinaryOp::BitXor | BinaryOp::BitAnd | BinaryOp::Shl | BinaryOp::Shr
    )
}

/// `path` followed by `steps`.
fn below(path: &[Step], steps: &[Step]) -> Vec<Step> {
    let mut below = path.to_vec();
    below.extend_from_slice(steps);
    below
}

/// The node an argument sits at, as the printer names it.
fn argument(path: &[Step], at: usize) -> Vec<Step> {
    below(path, &[Step::field("args"), Step::index(at)])
}
