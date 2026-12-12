//! A written type into the checker's type, and the two facts a fix needs.
//!
//! [`Ty`](crate::tree::Ty) is a type as the source writes it: a path, which §10
//! says is the full `module::name` path from the referring module, and the
//! arguments written inside `<…>`. [`Type`](crate::types::Type) is the same type
//! as the checker holds it, nominal in its module path and its name ([types.md]
//! §4). Lowering is the whole of the difference, and it takes two facts from the
//! referring item: the module it is written in, and the type parameters it may
//! name (§5).
//!
//! A one-segment path that names one of the item's type parameters is
//! [`Type::Param`]; any other one-segment path is an item of the writing module;
//! a longer path is the module it spells and its last segment. That is §10's
//! path rule applied locally, not name resolution: whether such an item exists
//! is [`WARP-E0102`](https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md)'s
//! question (warpboot#70), and nothing here asks it.
//!
//! The rest of the file is what the `E0101` fix reads: which two types a cast can
//! join under §7's table, the target a cast writes, and whether a type mentions a
//! parameter — a position whose expected type is a parameter cannot be compared
//! until inference exists (warpboot#81), and a mismatch there would be a guess.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md

use std::collections::BTreeSet;

use crate::tree::{Prim, Ty};
use crate::types::Type;

/// The type `value` denotes, written in `module`, naming `params`.
pub(super) fn ty(value: &Ty, module: &[String], params: &[String]) -> Type {
    match value {
        Ty::Prim(prim) => Type::Prim(*prim),
        Ty::Named { path, args } => {
            let lowered: Vec<Type> = args.iter().map(|arg| ty(arg, module, params)).collect();
            match path.as_slice() {
                [] => Type::Unit,
                [name] if params.iter().any(|param| param == name) => Type::Param(name.clone()),
                [name] if name == "List" && lowered.len() == 1 => {
                    Type::List(Box::new(lowered[0].clone()))
                }
                [name] if name == "Map" && lowered.len() == 2 => {
                    Type::Map(Box::new(lowered[0].clone()), Box::new(lowered[1].clone()))
                }
                [name] => Type::Named {
                    module: module.to_vec(),
                    name: name.clone(),
                    args: lowered,
                },
                _ => Type::Named {
                    module: path[..path.len() - 1].to_vec(),
                    name: path[path.len() - 1].clone(),
                    args: lowered,
                },
            }
        }
        Ty::Ref {
            lifetime,
            ty: inner,
        } => Type::Ref {
            lifetime: lifetime.clone(),
            ty: Box::new(ty(inner, module, params)),
        },
        Ty::RefMut {
            lifetime,
            ty: inner,
        } => Type::RefMut {
            lifetime: lifetime.clone(),
            ty: Box::new(ty(inner, module, params)),
        },
        Ty::Tuple(items) => {
            if items.is_empty() {
                Type::Unit
            } else {
                Type::Tuple(items.iter().map(|item| ty(item, module, params)).collect())
            }
        }
        Ty::Unit => Type::Unit,
        Ty::Fn {
            params: written,
            returns,
        } => Type::Fn {
            params: written
                .iter()
                .map(|param| ty(param, module, params))
                .collect(),
            returns: Box::new(ty(returns, module, params)),
        },
        Ty::Union(arms) => Type::Union(arms.iter().map(|arm| ty(arm, module, params)).collect()),
    }
}

/// Whether every declared type `value` names is one `declares` holds.
///
/// A name that denotes no type is `WARP-E0102 unresolved-name`'s condition and
/// not this check's ([diagnostics.md] §3), so a position whose required type
/// names a type the module does not declare is not compared: the position does
/// not require a known type, and a mismatch here would report one mistake with
/// the other code's message. What that leaves unknown is a name another module
/// declares — resolution's table is warpboot#70's — and the pinned corpus's
/// `-> Unit`, which the model spells `()` (warp#208) and which the pin move
/// rewrites.
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(super) fn known(value: &Type, module: &[String], declares: &BTreeSet<String>) -> bool {
    match value {
        Type::Prim(_) | Type::Unit => true,
        Type::Param(_) => false,
        Type::Named {
            module: declared,
            name,
            args,
        } => {
            declared.as_slice() == module
                && declares.contains(name)
                && args.iter().all(|arg| known(arg, module, declares))
        }
        Type::Ref { ty, .. } | Type::RefMut { ty, .. } => known(ty, module, declares),
        Type::Tuple(items) | Type::Union(items) => {
            items.iter().all(|item| known(item, module, declares))
        }
        Type::Fn { params, returns } => {
            params.iter().all(|param| known(param, module, declares))
                && known(returns, module, declares)
        }
        Type::List(item) => known(item, module, declares),
        Type::Map(key, value) => known(key, module, declares) && known(value, module, declares),
    }
}

/// Whether `value` names a type parameter anywhere inside it.
pub(super) fn mentions_param(value: &Type) -> bool {
    match value {
        Type::Param(_) => true,
        Type::Prim(_) | Type::Unit => false,
        Type::Named { args, .. } => args.iter().any(mentions_param),
        Type::Ref { ty, .. } | Type::RefMut { ty, .. } => mentions_param(ty),
        Type::Tuple(items) | Type::Union(items) => items.iter().any(mentions_param),
        Type::Fn { params, returns } => {
            params.iter().any(mentions_param) || mentions_param(returns)
        }
        Type::List(item) => mentions_param(item),
        Type::Map(key, value) => mentions_param(key) || mentions_param(value),
    }
}

/// Whether §7 defines a cast from `found` to `expected`.
///
/// §7's table is the whole of the answer: `Int` ↔ `U32`, `Int` ↔ `F64`, and
/// `U32` → `F64`, and no `as` between types that are not numeric. A direction
/// the table does not name is a mismatch with no fix, rather than a cast that
/// would not check.
pub(super) fn casts_between(found: &Type, expected: &Type) -> bool {
    matches!(
        (number(found), number(expected)),
        (Some("Int"), Some("U32"))
            | (Some("U32"), Some("Int"))
            | (Some("Int"), Some("F64"))
            | (Some("F64"), Some("Int"))
            | (Some("U32"), Some("F64"))
    )
}

/// The numeric primitive `value` is, when it is one.
pub(super) fn number(value: &Type) -> Option<&'static str> {
    match value {
        Type::Prim(Prim::Int) => Some("Int"),
        Type::Prim(Prim::U32) => Some("U32"),
        Type::Prim(Prim::F64) => Some("F64"),
        _ => None,
    }
}

/// The written target of a cast to `value`, when §7 gives one.
pub(super) fn cast_ty(value: &Type) -> Option<Ty> {
    match value {
        Type::Prim(prim) if number(value).is_some() => Some(Ty::Prim(*prim)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Type {
        Type::Named {
            module: vec!["a".to_owned()],
            name: name.to_owned(),
            args: Vec::new(),
        }
    }

    #[test]
    fn a_one_segment_path_is_the_writing_modules_item() {
        let written = Ty::Named {
            path: vec!["Header".to_owned()],
            args: Vec::new(),
        };

        assert_eq!(
            ty(&written, &["a".to_owned()], &[]),
            Type::Named {
                module: vec!["a".to_owned()],
                name: "Header".to_owned(),
                args: Vec::new(),
            }
        );
    }

    #[test]
    fn a_longer_path_names_its_own_module() {
        let written = Ty::Named {
            path: vec!["header".to_owned(), "Header".to_owned()],
            args: Vec::new(),
        };

        assert_eq!(
            ty(&written, &["a".to_owned()], &[]),
            Type::Named {
                module: vec!["header".to_owned()],
                name: "Header".to_owned(),
                args: Vec::new(),
            }
        );
    }

    #[test]
    fn a_type_parameter_is_not_a_named_item() {
        let written = Ty::Named {
            path: vec!["T".to_owned()],
            args: Vec::new(),
        };

        assert_eq!(
            ty(&written, &["a".to_owned()], &["T".to_owned()]),
            Type::Param("T".to_owned())
        );
    }

    #[test]
    fn the_cast_table_is_directional() {
        let int = Type::Prim(Prim::Int);
        let u32 = Type::Prim(Prim::U32);
        let f64 = Type::Prim(Prim::F64);

        assert!(casts_between(&f64, &int), "Int <-> F64");
        assert!(casts_between(&u32, &f64), "U32 -> F64");
        assert!(!casts_between(&f64, &u32), "§7 writes no F64 -> U32");
        assert!(!casts_between(&Type::Prim(Prim::String), &int));
        assert!(!casts_between(&named("Header"), &int));
    }

    #[test]
    fn a_parameter_anywhere_inside_is_mentioned() {
        let list = Type::List(Box::new(Type::Param("T".to_owned())));
        let pair = Type::Tuple(vec![Type::Prim(Prim::Int), Type::Param("A".to_owned())]);

        assert!(mentions_param(&list));
        assert!(mentions_param(&pair));
        assert!(!mentions_param(&Type::Prim(Prim::Int)));
        assert!(!mentions_param(&named("Header")));
    }
}
