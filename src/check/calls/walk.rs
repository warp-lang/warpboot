//! §4: a block, and the statements in it, walked for the positions §3 names.
//!
//! A block owns a scope: its `let` bindings are visible to the statements after
//! them and to its value, and not outside it (§4). A block's value is the type it
//! has, which is what a function body's value must be and what a nested block's
//! value is worth nothing for — only the outermost block stands in a position.
//!
//! Every statement is walked, and a statement has a position exactly where §3's
//! row names one: a `let` with a written type puts its initializer in one, a
//! `return` puts its value in one, and an assignment, a discarded expression, a
//! `break` and a `continue` are checked only for whatever is inside them. A
//! `let` with no written type is a position too: §8 infers the local from its
//! initializer, so `let x = 1` is an `Int` (see [`expr::type_in`]). An
//! assignment's target and value are typed to find calls and arithmetic inside
//! them and are not compared to each other: §3's row does not name assignment,
//! and a code is one condition.
//!
//! A bare `return` is the return position with `()` as its value (§2: the unit
//! type is the empty tuple, and §4's `return` with no value yields it), so it is
//! compared like any other value.

use crate::printer::Step;
use crate::tree::{Block, Statement};
use crate::types::Type;

use super::{Ctx, expr, lower};

/// Walks `block`, returning the type of its value when this model knows it.
///
/// `expected` is the type the block's value must have, for the one block that
/// stands in a position — a function's body. Every other block passes `None` and
/// only the expressions inside it are checked.
pub(super) fn block(
    ctx: &mut Ctx,
    block: &Block,
    path: &[Step],
    expected: Option<&Type>,
) -> Option<Type> {
    ctx.push_scope();

    for (position, statement) in block.statements.iter().enumerate() {
        let at = below(path, &[Step::field("statements"), Step::index(position)]);
        walk_statement(ctx, statement, &at);
    }

    let value = match &block.value {
        Some(value) => {
            let at = below(path, &[Step::field("value")]);
            let found = expr::type_in(ctx, value, &at, expected);
            if let Some(expected) = expected {
                ctx.compare(found.as_ref(), expected, &at);
            }
            found
        }
        None => None,
    };

    ctx.pop_scope();
    value
}

fn walk_statement(ctx: &mut Ctx, each: &Statement, path: &[Step]) {
    match each {
        Statement::Let(binding) => {
            let at = below(path, &[Step::field("value")]);

            let ty = match &binding.ty {
                Some(written) => {
                    let declared = lower::ty(written, ctx.module(), &ctx.params);
                    let found = expr::type_in(ctx, &binding.value, &at, Some(&declared));
                    ctx.compare(found.as_ref(), &declared, &at);
                    Some(declared)
                }
                None => expr::type_in(ctx, &binding.value, &at, None),
            };

            ctx.bind(&binding.name, ty);
        }
        Statement::Assign { target, value, .. } => {
            expr::type_of(ctx, target, &below(path, &[Step::field("target")]));
            expr::type_of(ctx, value, &below(path, &[Step::field("value")]));
        }
        Statement::Expr { value, .. } => {
            expr::type_of(ctx, value, &below(path, &[Step::field("value")]));
        }
        Statement::Return { value, .. } => match value {
            Some(value) => {
                let at = below(path, &[Step::field("value")]);
                let expected = ctx.returns.clone();
                let found = expr::type_in(ctx, value, &at, Some(&expected));
                ctx.compare(found.as_ref(), &expected, &at);
            }
            None => {
                let expected = ctx.returns.clone();
                ctx.compare(Some(&Type::Unit), &expected, path);
            }
        },
        Statement::Break { .. } | Statement::Continue { .. } => {}
    }
}

/// `path` followed by `steps`.
fn below(path: &[Step], steps: &[Step]) -> Vec<Step> {
    let mut below = path.to_vec();
    below.extend_from_slice(steps);
    below
}
