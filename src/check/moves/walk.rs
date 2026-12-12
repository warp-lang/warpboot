//! The positions [model.md] §2 names, walked for what they move.
//!
//! §2 moves a value in exactly two ways: "passing or assigning anything else
//! moves it". Every position this file walks in a *value* position is one of those
//! two or a place a value is produced into — a `let`'s initializer, a call's
//! argument, an operand, an assignment's value, a returned value, a block's value,
//! a tuple's or a struct literal's member, and a discarded expression statement —
//! and each passes [`value`], which is where a place that does not copy is marked
//! moved.
//!
//! The positions that only read a place pass [`read`]: a call's callee, a borrow's
//! operand, a `match`'s scrutinee, a `for`'s iterable, an index's base or target, a
//! dereference's operand, and a string's interpolation. Reading a place that was
//! moved is still `WARP-E0201`, and reading it never moves it again — which is
//! what keeps a fixed program fixed.
//!
//! What a value's *type* is comes from [`expr`](super::expr), and a place whose
//! type nobody knows is never moved: the state a use-after-move is about is only
//! recorded where the copy/move table has an answer.
//!
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md

use crate::printer::Step;
use crate::tree::{Block, Expr, Statement};
use crate::types::Type;

use super::expr::type_of;
use super::place::{self, Denoted};
use super::{Ctx, below};

/// Walks a block, returning the type of its value when the model knows it.
///
/// A `return`, a `break` and a `continue` end the path they stand on, so the
/// statements after one are not walked and the block has no value: they are code
/// the program cannot reach, and refusing a use in them would be reporting about
/// a program nobody can write.
pub(super) fn block(
    ctx: &mut Ctx,
    body: &Block,
    path: &[Step],
    expected: Option<&Type>,
) -> Option<Type> {
    ctx.push_scope();

    let mut ends = false;
    for (at, statement) in body.statements.iter().enumerate() {
        let at = below(path, &[Step::field("statements"), Step::index(at)]);
        if self::statement(ctx, statement, &at) {
            ends = true;
            break;
        }
    }

    let found = if ends {
        None
    } else {
        match &body.value {
            Some(trailing) => value(
                ctx,
                trailing,
                &below(path, &[Step::field("value")]),
                expected,
            ),
            None => None,
        }
    };

    ctx.pop_scope();
    found
}

/// Walks one statement, saying whether it ends the path.
fn statement(ctx: &mut Ctx, each: &Statement, path: &[Step]) -> bool {
    match each {
        Statement::Let(binding) => {
            let at = below(path, &[Step::field("value")]);
            let bound = match &binding.ty {
                Some(written) => {
                    let declared = place::written(ctx, written);
                    value(ctx, &binding.value, &at, Some(&declared));
                    Some(declared)
                }
                None => value(ctx, &binding.value, &at, None),
            };
            ctx.bind(&binding.name, bound);
            false
        }
        Statement::Assign {
            target,
            value: there,
            ..
        } => {
            let at = below(path, &[Step::field("value")]);
            value(ctx, there, &at, None);
            assign(ctx, target, &below(path, &[Step::field("target")]));
            false
        }
        Statement::Expr { value: expr, .. } => {
            value(ctx, expr, &below(path, &[Step::field("value")]), None);
            false
        }
        Statement::Return {
            value: Some(expr), ..
        } => {
            let returns = ctx.returns.clone();
            value(
                ctx,
                expr,
                &below(path, &[Step::field("value")]),
                Some(&returns),
            );
            true
        }
        Statement::Return { value: None, .. } => true,
        Statement::Break { .. } | Statement::Continue { .. } => true,
    }
}

/// Walks `expr` where its value is produced: the position §2 moves one in.
pub(super) fn value(
    ctx: &mut Ctx,
    expr: &Expr,
    path: &[Step],
    expected: Option<&Type>,
) -> Option<Type> {
    match place::denote(ctx, expr) {
        Some(denoted) => claim(ctx, &denoted, path),
        None => type_of(ctx, expr, path, expected),
    }
}

/// Produces the value of a place, which moves it when it does not copy.
fn claim(ctx: &mut Ctx, denoted: &Denoted, path: &[Step]) -> Option<Type> {
    if let Some(at) = ctx.moved_at(&denoted.root) {
        ctx.use_after_move(path, at);
        return denoted.ty.clone();
    }

    let Some(ty) = &denoted.ty else {
        return None;
    };

    if !denoted.fields.is_empty() {
        if !ty.is_copyable() {
            ctx.partial_move(path);
        }
        return Some(ty.clone());
    }

    if !ty.is_copyable() {
        ctx.moved(&denoted.root, path);
    }

    Some(ty.clone())
}

/// Walks `expr` where its value is only read: it is not moved from there.
pub(super) fn read(ctx: &mut Ctx, expr: &Expr, path: &[Step]) -> Option<Type> {
    match place::denote(ctx, expr) {
        Some(denoted) => {
            if let Some(at) = ctx.moved_at(&denoted.root) {
                ctx.use_after_move(path, at);
            }
            denoted.ty.clone()
        }
        None => type_of(ctx, expr, path, None),
    }
}

/// The place an assignment writes, and what writing it does to the state.
///
/// A whole binding is given a value, which is what makes it live again whatever
/// moved it; a field of a live value is a write and nothing moves; and a target
/// this pass does not track — an index, a dereference — is read for the places it
/// uses, so a use of a moved place there is still refused.
fn assign(ctx: &mut Ctx, target: &Expr, path: &[Step]) {
    match place::denote(ctx, target) {
        Some(denoted) if denoted.fields.is_empty() => ctx.revive(&denoted.root),
        Some(denoted) => {
            if let Some(at) = ctx.moved_at(&denoted.root) {
                ctx.use_after_move(path, at);
            }
        }
        None => {
            read(ctx, target, path);
        }
    }
}
