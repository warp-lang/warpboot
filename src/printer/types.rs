//! §3: the type grammar, with the parentheses a `fn` type's return and a union
//! arm need so the text reads back as the same type.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::spans::parenthesized;
use super::{Printed, Step};
use crate::tree::Ty;

pub(super) fn ty(value: &Ty) -> Printed {
    let mut text = Printed::new();
    match value {
        Ty::Prim(prim) => text.write(prim.name()),
        Ty::Named { path, args } => {
            text.write(&path.join("::"));
            if !args.is_empty() {
                text.write("<");
                text.list("args", args, ty_nested);
                text.write(">");
            }
        }
        Ty::Ref {
            lifetime,
            ty: inner,
        } => {
            text.write("&");
            text.write(&lifetime_text(lifetime));
            text.field("ty", ty_nested(inner));
        }
        Ty::RefMut {
            lifetime,
            ty: inner,
        } => {
            text.write("&");
            text.write(&lifetime_text(lifetime));
            text.write("mut ");
            text.field("ty", ty_nested(inner));
        }
        Ty::Tuple(items) => {
            text.write("(");
            text.list("items", items, ty_nested);
            if items.len() == 1 {
                text.write(",");
            }
            text.write(")");
        }
        Ty::Unit => text.write("()"),
        Ty::Fn { params, returns } => {
            text.write("fn(");
            text.list("params", params, ty);
            text.write(") -> ");
            text.field("returns", ty(returns));
        }
        Ty::Union(arms) => {
            for (at, arm) in arms.iter().enumerate() {
                if at > 0 {
                    text.write(" | ");
                }
                text.at(&[Step::field("arms"), Step::index(at)], union_arm(arm));
            }
        }
    }
    text.mark()
}

/// A type in a position where a `fn` type's return would swallow what follows.
pub(super) fn ty_nested(value: &Ty) -> Printed {
    match value {
        Ty::Fn { .. } | Ty::Union(_) => parenthesized(ty(value)),
        other => ty(other),
    }
}

/// An arm of a union: a `fn` type is parenthesized so its return does not reach
/// into the next arm.
fn union_arm(value: &Ty) -> Printed {
    match value {
        Ty::Fn { .. } => parenthesized(ty(value)),
        other => ty(other),
    }
}

fn lifetime_text(lifetime: &Option<String>) -> String {
    match lifetime {
        Some(lifetime) => format!("{lifetime} "),
        None => String::new(),
    }
}
