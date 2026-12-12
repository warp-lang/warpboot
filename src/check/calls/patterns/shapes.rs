//! The declared types of the module being checked, and what a name in a pattern
//! resolves to among them ([types.md] §4, [grammar.md] §6).
//!
//! A case pattern names a variant or a declared type, and typing its fields needs
//! the declaration: the fields it writes, in source order, each with the type the
//! declaration writes. That is the whole of this table. It holds the module's own
//! declarations, like [`super::Index`]; a declaration another module writes is
//! not read here, because the package-wide table is name resolution's
//! (warpboot#70) and a pattern over such a type is left untyped rather than typed
//! wrongly — [`super::lower::known`]'s rule as well.
//!
//! Two facts come with a declaration because a field's type cannot be read
//! without them: the type parameters it writes (§5), which decide whether a
//! one-segment name in a field is a parameter, and the arguments the scrutinee
//! supplied, which [`substitute`] puts in the parameters' place.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use std::collections::BTreeMap;

use crate::package::Module;
use crate::tree::{Field as Written, Item, Ty, TypeParam};
use crate::types::Type;

/// One declared type of the module being checked ([types.md] §4).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::check::calls) struct Shapes {
    /// Every `type` and `error` the module declares, by name.
    by_name: BTreeMap<String, Shape>,
}

/// A declared type: its parameters and the body §4 reads a struct or an enum
/// from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shape {
    /// The type parameters the declaration writes, in order; a lifetime is not
    /// one (§5).
    pub(super) params: Vec<String>,
    /// The fields, or the variants.
    body: Body,
}

/// What a declaration's body holds (§4).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Body {
    /// A struct's or an `error`'s fields, which are a case of their own.
    Fields(Vec<Member>),
    /// An enum's variants, each with its own fields.
    Variants(Vec<Variant>),
}

/// One field a declaration writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Member {
    /// The field's name.
    pub(super) name: String,
    /// Its type, as the declaration writes it.
    pub(super) ty: Ty,
}

/// One variant of an enum, and the fields it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Variant {
    /// The variant's name, which an uppercase pattern names.
    name: String,
    /// The fields the variant declares, in source order.
    members: Vec<Member>,
}

impl Shapes {
    /// The declared types `module` holds, by name.
    pub(in crate::check::calls) fn of(module: &Module) -> Self {
        let mut by_name = BTreeMap::new();

        for assigned in &module.items {
            let (params, body) = match &assigned.item {
                Item::Type(item) => (
                    params(&item.type_params),
                    if item.variants.is_empty() {
                        Body::Fields(fields(&item.fields))
                    } else {
                        Body::Variants(
                            item.variants
                                .iter()
                                .map(|variant| Variant {
                                    name: variant.name.clone(),
                                    members: fields(&variant.fields),
                                })
                                .collect(),
                        )
                    },
                ),
                Item::Error(item) => (Vec::new(), Body::Fields(fields(&item.fields))),
                _ => continue,
            };

            by_name.insert(assigned.item.name().to_owned(), Shape { params, body });
        }

        Self { by_name }
    }

    /// The declaration `name` names, when the module declares one.
    pub(super) fn get(&self, name: &str) -> Option<&Shape> {
        self.by_name.get(name)
    }

    /// Whether `member`, a union member, is the case the pattern path `named`
    /// names.
    ///
    /// A `match` over a union has one arm per member ([decision 0002]), so an
    /// arm's candidate is the member its pattern names: the member's own name, or
    /// a variant that member declares. A bare name names a type of the checking
    /// module and a qualified one names the module it spells ([types.md] §10), so
    /// the leading segments are compared with the member's module.
    ///
    /// [decision 0002]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0002-error-cases-in-the-return-type.md
    /// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
    pub(super) fn claims(&self, member: &Type, named: &[String], module: &[String]) -> bool {
        let Type::Named {
            module: declared,
            name,
            ..
        } = member
        else {
            return false;
        };
        let Some((last, lead)) = named.split_last() else {
            return false;
        };
        let qualified = if lead.is_empty() { module } else { lead };
        if qualified != declared.as_slice() {
            return false;
        }

        last == name
            || self
                .by_name
                .get(name)
                .is_some_and(|shape| shape.variant(last).is_some())
    }
}

impl Shape {
    /// The fields the case `named` carries, when this declaration has that case.
    ///
    /// A variant's name gives its fields; the declaration's own name gives a
    /// struct's or an `error`'s, or an enum's — which has none of its own, so an
    /// enum matched by its name writes no fields. A variant and the type it
    /// belongs to may share a name, and §6's order settles which is meant: an
    /// uppercase name is a variant first.
    pub(super) fn case(
        &self,
        name: &str,
        named: &[String],
        module: &[String],
    ) -> Option<&[Member]> {
        let (last, lead) = named.split_last()?;
        if !lead.is_empty() && lead != module {
            return None;
        }

        match &self.body {
            Body::Variants(_) => match self.variant(last) {
                Some(variant) => Some(&variant.members),
                None if last == name => Some(&[]),
                None => None,
            },
            Body::Fields(members) => (last == name).then_some(members.as_slice()),
        }
    }

    /// One of this declaration's variants, when the body holds variants.
    fn variant(&self, name: &str) -> Option<&Variant> {
        match &self.body {
            Body::Variants(variants) => variants.iter().find(|variant| variant.name == name),
            Body::Fields(_) => None,
        }
    }
}

/// The fields a written declaration gives, by name and type.
fn fields(written: &[Written]) -> Vec<Member> {
    written
        .iter()
        .map(|field| Member {
            name: field.name.clone(),
            ty: field.ty.clone(),
        })
        .collect()
}

/// The type parameters a declaration writes, by name (§5).
fn params(written: &[TypeParam]) -> Vec<String> {
    written
        .iter()
        .filter_map(|param| match param {
            TypeParam::Type(name) => Some(name.clone()),
            TypeParam::Lifetime(_) => None,
        })
        .collect()
}

/// `value` with each type parameter in `params` replaced by its argument (§5).
///
/// A declaration's fields are written in the declaration's own terms, so
/// `type Pair<A> { first: A }` matched against a `Pair<U32>` binds a `U32`. §5's
/// instantiation is uniform and not monomorphised during checking, which is why
/// this is a substitution and not a new type. A parameter with no argument — a
/// scrutinee that wrote fewer than the declaration declares — stays a parameter,
/// which no position compares ([`super::lower::known`]).
pub(super) fn substitute(value: &Type, params: &[String], args: &[Type]) -> Type {
    match value {
        Type::Param(name) => match params.iter().position(|param| param == name) {
            Some(at) => args.get(at).cloned().unwrap_or_else(|| value.clone()),
            None => value.clone(),
        },
        Type::Prim(_) | Type::Unit => value.clone(),
        Type::Named {
            module,
            name,
            args: written,
        } => Type::Named {
            module: module.clone(),
            name: name.clone(),
            args: written
                .iter()
                .map(|arg| substitute(arg, params, args))
                .collect(),
        },
        Type::Ref { lifetime, ty } => Type::Ref {
            lifetime: lifetime.clone(),
            ty: Box::new(substitute(ty, params, args)),
        },
        Type::RefMut { lifetime, ty } => Type::RefMut {
            lifetime: lifetime.clone(),
            ty: Box::new(substitute(ty, params, args)),
        },
        Type::Tuple(items) => Type::Tuple(
            items
                .iter()
                .map(|item| substitute(item, params, args))
                .collect(),
        ),
        Type::Fn {
            params: written,
            returns,
        } => Type::Fn {
            params: written
                .iter()
                .map(|param| substitute(param, params, args))
                .collect(),
            returns: Box::new(substitute(returns, params, args)),
        },
        Type::Union(arms) => Type::Union(
            arms.iter()
                .map(|arm| substitute(arm, params, args))
                .collect(),
        ),
        Type::List(item) => Type::List(Box::new(substitute(item, params, args))),
        Type::Map(key, value) => Type::Map(
            Box::new(substitute(key, params, args)),
            Box::new(substitute(value, params, args)),
        ),
    }
}
