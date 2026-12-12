//! Every name an item binds, wherever in it the binding sits.
//!
//! Scoping is not this slice's question, so a name bound anywhere counts
//! everywhere in the item: a `let` in one arm makes its name known in another.
//! That is what keeps an unresolved-name report to names nothing accounts for —
//! a scoping mistake is a different code's business, and reporting it as an
//! unknown name would bury the finding this check exists for.

use std::collections::BTreeSet;

use crate::tree::{Block, Expr, Item, Pattern, Statement, StringPart, TypeParam};

/// Every name the item binds anywhere in it.
pub(super) fn of(item: &Item) -> BTreeSet<String> {
    let mut bound = BTreeSet::new();

    match item {
        Item::Fn(item) => {
            for param in &item.params {
                bound.insert(param.name.clone());
            }
            bound.extend(names(&item.type_params).map(str::to_owned));
            collect_block(&item.body, &mut bound);
            for example in &item.examples {
                collect_block(&example.body, &mut bound);
            }
        }
        Item::Primitive(item) => {
            for param in &item.params {
                bound.insert(param.name.clone());
            }
            bound.extend(names(&item.type_params).map(str::to_owned));
        }
        Item::Type(item) => bound.extend(names(&item.type_params).map(str::to_owned)),
        Item::Instruction(_) | Item::Skill(_) | Item::Error(_) | Item::Const(_) => {}
    }

    bound
}

/// The name each type parameter is written with.
pub(super) fn names(params: &[TypeParam]) -> impl Iterator<Item = &str> {
    params.iter().map(|param| match param {
        TypeParam::Lifetime(name) | TypeParam::Type(name) => name.as_str(),
    })
}

fn collect_block(block: &Block, bound: &mut BTreeSet<String>) {
    for statement in &block.statements {
        match statement {
            Statement::Let(binding) => {
                bound.insert(binding.name.clone());
                collect_expr(&binding.value, bound);
            }
            Statement::Assign { target, value, .. } => {
                collect_expr(target, bound);
                collect_expr(value, bound);
            }
            Statement::Expr { value, .. } => collect_expr(value, bound),
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    collect_expr(value, bound);
                }
            }
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }

    if let Some(value) = &block.value {
        collect_expr(value, bound);
    }
}

fn collect_expr(value: &Expr, bound: &mut BTreeSet<String>) {
    match value {
        Expr::Call { callee, args, .. } => {
            collect_expr(callee, bound);
            for arg in args {
                collect_expr(arg, bound);
            }
        }
        Expr::Index { base, index } => {
            collect_expr(base, bound);
            collect_expr(index, bound);
        }
        Expr::Field { base, .. } | Expr::TupleIndex { base, .. } => collect_expr(base, bound),
        Expr::Try(inner)
        | Expr::Not(inner)
        | Expr::Neg(inner)
        | Expr::Borrow(inner)
        | Expr::BorrowMut(inner)
        | Expr::Deref(inner) => collect_expr(inner, bound),
        Expr::And(left, right) | Expr::Or(left, right) | Expr::Binary { left, right, .. } => {
            collect_expr(left, bound);
            collect_expr(right, bound);
        }
        Expr::Cast { value, .. } => collect_expr(value, bound),
        Expr::Block(block) => collect_block(block, bound),
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            collect_expr(condition, bound);
            collect_block(then, bound);
            if let Some(otherwise) = otherwise {
                collect_expr(otherwise, bound);
            }
        }
        Expr::While { condition, body } => {
            collect_expr(condition, bound);
            collect_block(body, bound);
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => {
            collect_pattern(pattern, bound);
            collect_expr(iterable, bound);
            collect_block(body, bound);
        }
        Expr::Match { scrutinee, arms } => {
            collect_expr(scrutinee, bound);
            for arm in arms {
                collect_pattern(&arm.pattern, bound);
                collect_expr(&arm.value, bound);
            }
        }
        Expr::StructLit { fields, .. } | Expr::ErrorLit { fields, .. } => {
            for (_, field) in fields {
                collect_expr(field, bound);
            }
        }
        Expr::Tuple(items) => {
            for item in items {
                collect_expr(item, bound);
            }
        }
        Expr::String(parts) => {
            for part in parts {
                if let StringPart::Expr(inner) = part {
                    collect_expr(inner, bound);
                }
            }
        }
        Expr::Name(_)
        | Expr::Path(_)
        | Expr::Int(_)
        | Expr::Float(_)
        | Expr::Bool(_)
        | Expr::Unit => {}
    }
}

fn collect_pattern(value: &Pattern, bound: &mut BTreeSet<String>) {
    match value {
        Pattern::Bind(name) => {
            bound.insert(name.clone());
        }
        Pattern::Variant { fields, .. } => {
            if let Some(fields) = fields {
                for (name, inner) in fields {
                    // `Circle { radius }` binds `radius`; `Circle { radius: r }`
                    // binds `r` and only names the field.
                    match inner {
                        Some(inner) => collect_pattern(inner, bound),
                        None => {
                            bound.insert(name.clone());
                        }
                    }
                }
            }
        }
        Pattern::Tuple(items) => {
            for item in items {
                collect_pattern(item, bound);
            }
        }
        Pattern::Wild | Pattern::Lit(_) => {}
    }
}
