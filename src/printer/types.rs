//! §3: the type grammar, with the parentheses a `fn` type's return and a union
//! arm need so the text reads back as the same type.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use crate::tree::Ty;

/// A type in a position where a `fn` type's return would swallow what follows.
pub(super) fn ty_nested(value: &Ty) -> String {
    match value {
        Ty::Fn { .. } | Ty::Union(_) => format!("({})", ty(value)),
        other => ty(other),
    }
}

pub(super) fn ty(value: &Ty) -> String {
    match value {
        Ty::Prim(prim) => prim.name().to_owned(),
        Ty::Named { path, args } => {
            let mut text = path.join("::");
            if !args.is_empty() {
                let args: Vec<String> = args.iter().map(ty_nested).collect();
                text.push('<');
                text.push_str(&args.join(", "));
                text.push('>');
            }
            text
        }
        Ty::Ref {
            lifetime,
            ty: inner,
        } => {
            format!("&{}{}", lifetime_text(lifetime), ty_nested(inner))
        }
        Ty::RefMut {
            lifetime,
            ty: inner,
        } => {
            format!("&{}mut {}", lifetime_text(lifetime), ty_nested(inner))
        }
        Ty::Tuple(items) => {
            let items: Vec<String> = items.iter().map(ty_nested).collect();
            if items.len() == 1 {
                format!("({},)", items[0])
            } else {
                format!("({})", items.join(", "))
            }
        }
        Ty::Unit => "()".to_owned(),
        Ty::Fn { params, returns } => {
            let params: Vec<String> = params.iter().map(ty).collect();
            format!("fn({}) -> {}", params.join(", "), ty(returns))
        }
        Ty::Union(arms) => {
            let arms: Vec<String> = arms
                .iter()
                .map(|arm| match arm {
                    Ty::Fn { .. } => format!("({})", ty(arm)),
                    other => ty(other),
                })
                .collect();
            arms.join(" | ")
        }
    }
}

fn lifetime_text(lifetime: &Option<String>) -> String {
    match lifetime {
        Some(lifetime) => format!("{lifetime} "),
        None => String::new(),
    }
}
