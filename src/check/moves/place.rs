//! What a place is, and the type each of its shapes has ([model.md] §2, [types.md]
//! §2).
//!
//! §2 decides everything this pass reports, and it needs one thing from the type
//! model to do it: whether the value a place holds copies or moves. That is
//! [`Type::is_copyable`], and the type it is asked about is this file's job.
//!
//! A place is a **local binding**, or a **named field** of one, resolved through
//! the struct a module declares. A binding is the only thing that can be moved
//! whole, because §2 has no partial moves: moving a field out of a value is
//! `WARP-E0202`, so a field's state is never tracked on its own — the field's
//! *type* is all the refusal needs.
//!
//! The shapes this does not resolve, and why each is a silence rather than an
//! answer:
//!
//! - **An access through a reference** — `r.field`, `r[i]`, `r.len` — reads the
//!   place the reference denotes, which is in the referent and not in the binding
//!   ([types.md] §3 R7, [decision 0015]), and a move out of a live borrow is
//!   `WARP-E0206 use-while-borrowed` rather than this pass's. Answering `None` is
//!   that boundary, and it is the one #84's text draws: "a move through a
//!   reference is refused by the borrow rules, not this unit".
//! - **`*r`** is a place of the referent's type ([decision 0018]) and reading it
//!   moves when the referent does not copy, which is R2's refusal for the same
//!   reason ([decision 0019]).
//! - **An index and a tuple index** are `types.md` §6's and #83's places, with
//!   operations `.len`, `insert` and `remove` still unspelled. A tuple member read
//!   copies or moves by the same table, and the unit that says which is the place
//!   model's.
//! - **A field of a type outside this module** needs cross-module resolution,
//!   which is warpboot#70's.
//!
//! A field's type is what its declaration writes, lowered in the declaration's
//! own module and parameters. Nothing is substituted for a instantiation's
//! arguments: a field written `t: T` keeps `T`, and an unbounded parameter is
//! treated as movable, which is [decision 0019]'s reading of `*v` on an unbounded
//! `V` and therefore the reading this pass inherits rather than chooses.
//!
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [decision 0015]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0015-an-access-reads-through-a-reference.md
//! [decision 0018]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0018-a-dereference-denotes-the-referent.md
//! [decision 0019]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0019-nothing-copies-a-value-out-of-a-borrow.md

use std::collections::BTreeMap;

use crate::check::calls::lower;
use crate::package::Module;
use crate::tree::{Expr, Item, Ty, TypeParam};
use crate::types::Type;

use super::Ctx;

/// One place this pass tracks: the binding it is rooted in, and the fields read
/// from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Denoted {
    /// The local binding at the root, which is the thing that moves.
    pub root: String,
    /// The field names, from the root outwards.
    pub fields: Vec<String>,
    /// The type of the outermost place, when the model knows it.
    pub ty: Option<Type>,
}

/// The items one module declares, as a field access or a callee needs them.
///
/// The field table is §2's `E0202`: a field of a `type` that writes fields is a
/// struct's field, and a field of a `type` that writes variants is not one — a
/// value of that type does not have the field, whatever a variant carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Table {
    /// The module path every name here is written in, segment by segment (§10).
    module: Vec<String>,
    /// Each struct this module declares: its name, and its fields' types.
    structs: BTreeMap<String, BTreeMap<String, Type>>,
    /// What each function, primitive and constant is, by name.
    items: BTreeMap<String, Signature>,
}

/// What a name of the module denotes when it is read or called.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Signature {
    /// A function or a primitive: what it returns.
    Function(Type),
    /// A constant: the type it declares.
    Value(Type),
}

impl Table {
    /// The table of `module`, whose declarations are written in `path`.
    pub(super) fn of(module: &Module, path: &[String]) -> Self {
        let mut structs = BTreeMap::new();
        let mut items = BTreeMap::new();

        for assigned in &module.items {
            match &assigned.item {
                Item::Type(item) => {
                    if item.fields.is_empty() || !item.variants.is_empty() {
                        continue;
                    }

                    let params = params(&item.type_params);
                    structs.insert(
                        item.name.clone(),
                        item.fields
                            .iter()
                            .map(|field| (field.name.clone(), lower::ty(&field.ty, path, &params)))
                            .collect(),
                    );
                }
                Item::Fn(item) => {
                    let params = params(&item.type_params);
                    items.insert(
                        item.name.clone(),
                        Signature::Function(lower::ty(&item.returns, path, &params)),
                    );
                }
                Item::Primitive(item) => {
                    let params = params(&item.type_params);
                    items.insert(
                        item.name.clone(),
                        Signature::Function(lower::ty(&item.returns, path, &params)),
                    );
                }
                Item::Const(item) => {
                    items.insert(
                        item.name.clone(),
                        Signature::Value(lower::ty(&item.ty, path, &[])),
                    );
                }
                _ => {}
            }
        }

        Self {
            module: path.to_vec(),
            structs,
            items,
        }
    }

    /// The type of the field `name` of a value of `base`.
    ///
    /// `None` when `base` is not a struct this module declares, which is every
    /// access the module cannot answer for.
    fn field(&self, base: &Type, name: &str) -> Option<Type> {
        let Type::Named {
            module,
            name: declared,
            ..
        } = base
        else {
            return None;
        };

        if module != &self.module {
            return None;
        }

        self.structs.get(declared)?.get(name).cloned()
    }

    /// The type a value of a declaration this module makes has, as a literal
    /// writes it.
    ///
    /// The literal names its declaration by one segment ([grammar.md] §5), so the
    /// type is that name in this module. Whether the name names anything is
    /// `WARP-E0102`'s question, not this pass's: typing the literal this way
    /// cannot invent a diagnostic, because the only thing the answer decides is
    /// whether a value built from it copies.
    fn named(&self, name: &str) -> Type {
        Type::Named {
            module: self.module.clone(),
            name: name.to_owned(),
            args: Vec::new(),
        }
    }

    /// The type a read of `name` yields, when `name` is a constant.
    ///
    /// A function's name yields a function value rather than its return type, and
    /// §3's `fn(…)` type is the model's; answering `None` is that boundary rather
    /// than the wrong type.
    pub(super) fn value(&self, name: &str) -> Option<Type> {
        match self.items.get(name)? {
            Signature::Value(ty) => Some(ty.clone()),
            Signature::Function(_) => None,
        }
    }

    /// What a call of `callee` returns, when the callee is one this table holds.
    pub(super) fn returns(&self, name: &str) -> Option<Type> {
        match self.items.get(name)? {
            Signature::Function(returns) => {
                if lower::mentions_param(returns) {
                    None
                } else {
                    Some(returns.clone())
                }
            }
            Signature::Value(ty) => Some(ty.clone()),
        }
    }
}

/// The type parameters an item declares, by name (§5).
fn params(declared: &[TypeParam]) -> Vec<String> {
    declared
        .iter()
        .filter_map(|param| match param {
            TypeParam::Type(name) => Some(name.clone()),
            TypeParam::Lifetime(_) => None,
        })
        .collect()
}

/// The place `expr` denotes, if this pass tracks it.
pub(super) fn denote(ctx: &Ctx, expr: &Expr) -> Option<Denoted> {
    match expr {
        Expr::Name(name) => local(ctx, name),
        Expr::Path(segments) => match segments.as_slice() {
            [name] => local(ctx, name),
            _ => None,
        },
        Expr::Field { base, name } => {
            let inner = denote(ctx, base)?;
            let ty = ctx.table().field(inner.ty.as_ref()?, name)?;

            let mut fields = inner.fields;
            fields.push(name.clone());
            Some(Denoted {
                root: inner.root,
                fields,
                ty: Some(ty),
            })
        }
        _ => None,
    }
}

/// A one-segment name that is bound in scope, with the type it is bound at.
fn local(ctx: &Ctx, name: &str) -> Option<Denoted> {
    let slot = ctx.slot(name)?;

    Some(Denoted {
        root: name.to_owned(),
        fields: Vec::new(),
        ty: slot.ty.clone(),
    })
}

/// The type a struct or error literal writes, which is its declaration's.
pub(super) fn literal(ctx: &Ctx, name: &str) -> Type {
    ctx.table().named(name)
}

/// The type of a written type in the item being walked (§5, §10).
pub(super) fn written(ctx: &Ctx, ty: &Ty) -> Type {
    lower::ty(ty, ctx.module(), ctx.type_params())
}
