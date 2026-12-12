//! §6: a pattern typed against the value it matches, and the names it binds.
//!
//! A pattern is not a value and has no type of its own; what it has is a
//! *candidate*, the type of the thing it is matched against, and every rule here
//! is §6's statement of what a pattern proves about one. The candidate comes from
//! the position that holds the pattern: a `match` arm's is its scrutinee, and a
//! `for`'s is the element the collection yields ([grammar.md] §5: "over a
//! `List<T>` it yields `&T`; over a `Map<K, V>` it yields `(&K, &V)`"). A `let`
//! names no pattern: its
//! left side is an identifier, and [`super::walk`] binds it from its initializer.
//!
//! What §6 says, in the order [`against`] applies it:
//!
//! - **An uppercase name names a case**: one of the variants of the enum the
//!   scrutinee has, or the declared type itself — a struct, an `error`, or an enum
//!   matched by its own name, which is what [types.md] §4's body shape decides
//!   ([`shapes`]). The fields the pattern writes are the fields the declaration
//!   gives, each typed from the type the declaration writes, with [types.md] §5's
//!   arguments substituted by the scrutinee's ([`shapes::substitute`]). A
//!   field the declaration does not have is not reported: the code for it does not
//!   exist yet ([warp#172]) and inventing one is not this check's business.
//! - **A lowercase name binds the value it matches**, at exactly the candidate's
//!   type — through [`borrowed`], which is §6's reference rule below.
//! - **A literal matches the scrutinee's value**, so it must be of the scrutinee's
//!   type: `match code { "ok" => … }` over an `Int` is `WARP-E0101
//!   type-mismatch` with the scrutinee's type as `types.expected` and the
//!   literal's as `types.found`. [types.md] §7 gives a literal its type: an integer is a
//!   `U32` when its context is one and an `Int` otherwise, a float is an `F64`, a
//!   bool is a `Bool`, and a string is a `&String` ([decision 0020]). A pattern
//!   writes no cast, so the diagnostic carries no fix
//!   ([`Ctx::mismatch_in_pattern`]).
//! - **A tuple pattern is typed member for member** against a candidate tuple of
//!   the same arity.
//!
//! **A reference scrutinee matches its referent** and every binding is a
//! reference to what it would otherwise take — one reference per reference
//! peeled, which is why `Dot { at }` matched against a `&Shape` binds
//! `at: &Point` and the pin's `area` reads `from.x` through it ([grammar.md] §6,
//! [decision 0015]). The reference is applied wherever the binding emerges, so a
//! bind deeper in a pattern gets the same treatment: `for value in values` over a
//! `&List<Int>` binds `&Int`, and `*value` is the `Int` it compares. It is the
//! only binding mode — there is no `ref` and no `*` in a pattern — and it applies
//! to a copyable value too. That last point is what the pin settles: an `Int` read
//! out of a live borrow cannot be copied out ([decision 0019]), so a binding of a
//! `&Int` is a `&Int` and not an `Int`.
//!
//! **An exclusive reference is not guessed at.** [grammar.md] §6 says a binding is "a
//! reference" and does not say which kind, and whether a binding of an
//! `&mut Shape` is a `&mut Point` or a `&Point` decides whether the arm's body may
//! write through it; both readings obey every sentence the specification writes,
//! so [`borrowed`] answers `None` for one and the binding is left in scope and
//! untyped rather than typed with a coin toss ([warp#264]).
//!
//! **Two shapes have no code and are therefore silent**, which is a gap in the
//! catalogue rather than an acceptance: a tuple pattern whose arity is not the
//! scrutinee's, and an uppercase name that names no case the scrutinee's type
//! carries. Both are one condition — the pattern's shape is not a shape of the
//! scrutinee's type — and [warp#265] asks for its code, because allocating one
//! here is a breaking change.
//!
//! A variant path that names nothing at all is `WARP-E0102 unresolved-name`, and
//! that is name resolution's (`src/check/names/`, warpboot#70): this file types
//! the case a name resolved to and does not decide whether it resolves.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [warp#172]: https://github.com/warp-lang/warp/issues/172
//! [warp#264]: https://github.com/warp-lang/warp/issues/264
//! [warp#265]: https://github.com/warp-lang/warp/issues/265
//! [decision 0015]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0015-an-access-reads-through-a-reference.md
//! [decision 0019]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0019-nothing-copies-a-value-out-of-a-borrow.md
//! [decision 0020]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0020-a-string-literal-borrows-a-string.md

use crate::printer::Step;
use crate::tree::{Lit, Pattern, Prim};
use crate::types::Type;

use super::{Ctx, lower};
pub(super) use shapes::Shapes;

mod shapes;

#[cfg(test)]
mod tests;

/// Types `pattern` against the value it matches, binding its names into the
/// current scope.
///
/// `candidate` is the scrutinee's type, or the element a `for` iterates; `None`
/// is a type this model does not know, and then every name is bound and left
/// untyped ([`untyped`]), so a name still hides an item of the same name and no
/// position it stands in is compared.
pub(super) fn typed(ctx: &mut Ctx, pattern: &Pattern, candidate: Option<&Type>, path: &[Step]) {
    let Some(candidate) = candidate else {
        return untyped(ctx, pattern);
    };
    let Some(member) = union_member(&ctx.index.shapes, ctx.module(), candidate, pattern) else {
        return untyped(ctx, pattern);
    };

    against(ctx, pattern, &member, &[], path);
}

/// Binds every name `pattern` introduces, each with no known type.
///
/// What a pattern's binding means needs the candidate type, so a pattern whose
/// candidate this model cannot type keeps its names in scope and untyped: in
/// scope, so nothing of the same name resolves past them, and untyped, so no
/// position they stand in reports a mismatch.
pub(super) fn untyped(ctx: &mut Ctx, pattern: &Pattern) {
    match pattern {
        Pattern::Bind(name) => ctx.bind(name, None),
        Pattern::Tuple(items) => {
            for item in items {
                untyped(ctx, item);
            }
        }
        Pattern::Variant { fields, .. } => {
            for (_, field) in fields.iter().flatten() {
                if let Some(field) = field {
                    untyped(ctx, field);
                }
            }
        }
        Pattern::Wild | Pattern::Lit(_) => {}
    }
}

/// Binds the names a case pattern writes, each with no known type.
///
/// The fallback for a case this check cannot read — a type another module
/// declares, a declaration this module does not hold, a field the declaration
/// does not have — so a name is still in scope and nothing of the same name
/// resolves past it.
fn untyped_fields(ctx: &mut Ctx, written: Option<&[(String, Option<Pattern>)]>) {
    for (field, pattern) in written.into_iter().flatten() {
        untyped_field(ctx, field, pattern.as_ref());
    }
}

/// One field of a case pattern, bound and untyped.
fn untyped_field(ctx: &mut Ctx, field: &str, pattern: Option<&Pattern>) {
    match pattern {
        None => ctx.bind(field, None),
        Some(pattern) => untyped(ctx, pattern),
    }
}

/// The element a `for` binds, when the iterable's type says what it yields.
///
/// §5 writes it: over a `List<T>` a `for` yields `&T` and over a `Map<K, V>` it
/// yields `(&K, &V)`, "every binding a borrow of the collection". A reference to
/// a collection yields the collection's element too — an access reads the
/// referent ([decision 0015]) — and anything else yields nothing this check
/// knows.
///
/// [decision 0015]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0015-an-access-reads-through-a-reference.md
pub(super) fn element(value: &Type) -> Option<Type> {
    let (inner, _) = peel(value);

    match inner {
        Type::List(item) => Some(shared(item)),
        Type::Map(key, value) => Some(Type::Tuple(vec![shared(key), shared(value)])),
        _ => None,
    }
}

/// A shared reference to `ty`, with its lifetime elided ([types.md] §9).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
fn shared(ty: &Type) -> Type {
    Type::Ref {
        lifetime: None,
        ty: Box::new(ty.clone()),
    }
}

/// The union member an arm's pattern names, or the scrutinee itself.
///
/// A union has one member per case ([decision 0002]), so a pattern naming a case
/// is typed against that member and not against the union: `BadMagic { got }`
/// over `Header | BadMagic` takes `got` from `BadMagic`'s declaration. A bind, a
/// wildcard, a literal and a tuple are matched against the scrutinee itself, and
/// a union they cannot single out is left untyped rather than guessed. Two
/// members answering to one name is not a choice this can make, so it is not made.
///
/// [decision 0002]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0002-error-cases-in-the-return-type.md
fn union_member(
    shapes: &Shapes,
    module: &[String],
    scrutinee: &Type,
    pattern: &Pattern,
) -> Option<Type> {
    let Type::Union(arms) = scrutinee else {
        return Some(scrutinee.clone());
    };
    let Pattern::Variant { path, .. } = pattern else {
        return Some(scrutinee.clone());
    };

    let mut found = None;
    for arm in arms {
        if !shapes.claims(arm, path, module) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(arm.clone());
    }

    found
}

/// `pattern` against `candidate`, through the references `lens` already peeled.
fn against(ctx: &mut Ctx, pattern: &Pattern, candidate: &Type, lens: &[bool], path: &[Step]) {
    let (inner, peeled) = peel(candidate);
    let mut stack = lens.to_vec();
    stack.extend_from_slice(&peeled);

    match pattern {
        Pattern::Wild => {}
        Pattern::Bind(name) => ctx.bind(name, borrowed(inner, &stack)),
        Pattern::Lit(literal) => matched(ctx, literal, inner, path),
        Pattern::Tuple(items) => {
            let Type::Tuple(members) = inner else {
                return untyped(ctx, pattern);
            };
            if members.len() != items.len() {
                return untyped(ctx, pattern);
            }

            for (at, (item, member)) in items.iter().zip(members).enumerate() {
                let at_path = below(path, &[Step::field("items"), Step::index(at)]);
                against(ctx, item, member, &stack, &at_path);
            }
        }
        Pattern::Variant {
            path: named,
            fields,
        } => {
            case(ctx, inner, named, fields.as_deref(), &stack, path);
        }
    }
}

/// The fields a case pattern writes, each typed from the declaration's.
fn case(
    ctx: &mut Ctx,
    candidate: &Type,
    named: &[String],
    written: Option<&[(String, Option<Pattern>)]>,
    lens: &[bool],
    path: &[Step],
) {
    let Type::Named { module, name, args } = candidate else {
        return untyped_fields(ctx, written);
    };
    if module.as_slice() != ctx.module() {
        return untyped_fields(ctx, written);
    }

    let Some(declared) = ctx.index.shapes.get(name) else {
        return untyped_fields(ctx, written);
    };
    let Some(members) = declared.case(name, named, ctx.module()) else {
        return untyped_fields(ctx, written);
    };
    let Some(written) = written else {
        return;
    };

    for (at, (field, pattern)) in written.iter().enumerate() {
        let Some(member) = members.iter().find(|member| &member.name == field) else {
            untyped_field(ctx, field, pattern.as_ref());
            continue;
        };
        let ty = shapes::substitute(
            &lower::ty(&member.ty, ctx.module(), &declared.params),
            &declared.params,
            args,
        );

        match pattern {
            None => ctx.bind(field, borrowed(&ty, lens)),
            Some(pattern) => {
                let at_path = below(
                    path,
                    &[
                        Step::field("fields"),
                        Step::index(at),
                        Step::field("pattern"),
                    ],
                );
                against(ctx, pattern, &ty, lens, &at_path);
            }
        }
    }
}

/// A literal pattern against the value it matches (§7).
///
/// [types.md] §7 types the literal, so the comparison is the one every position
/// makes: a literal of another type is `WARP-E0101`. The span is the pattern's
/// own, because a literal pattern prints as the value it matches and the printer
/// marks no node below it ([contract §6]).
///
/// The check is silent where the candidate names a type this module does not
/// declare, which is [`lower::known`]'s rule — a name nobody resolved must not be
/// reported with a mismatch's message.
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
/// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
fn matched(ctx: &mut Ctx, literal: &Lit, candidate: &Type, path: &[Step]) {
    if !lower::known(candidate, ctx.module(), &ctx.index.types) {
        return;
    }

    let found = literal_ty(literal, candidate);
    if super::accepts(candidate, &found) {
        return;
    }

    ctx.mismatch_in_pattern(candidate, &found, path);
}

/// The type [types.md] §7 gives a literal pattern, in a context that requires
/// `candidate`.
///
/// An integer is the `U32` a `U32` context gives it and an `Int` otherwise — the
/// two types §7 gives one, so `match n { 0 => … }` over an `F64` is an `Int`
/// against an `F64`. A float is always `F64`, a bool is `Bool`, and a string is
/// the `&String` §7 says a source literal is ([decision 0020]).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
/// [decision 0020]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0020-a-string-literal-borrows-a-string.md
fn literal_ty(literal: &Lit, candidate: &Type) -> Type {
    match literal {
        Lit::Int(_) => Type::Prim(match candidate {
            Type::Prim(Prim::U32) => Prim::U32,
            _ => Prim::Int,
        }),
        Lit::Float(_) => Type::Prim(Prim::F64),
        Lit::Bool(_) => Type::Prim(Prim::Bool),
        Lit::String(_) => shared(&Type::Prim(Prim::String)),
    }
}

/// The type a pattern matches and the references peeled to reach it.
///
/// [grammar.md] §6: "if the scrutinee is a reference, the pattern matches the
/// referent and every binding is a reference to what the pattern would otherwise
/// move". The flags are the kind of each reference, outermost first, which
/// [`borrowed`] replays around a binding.
///
/// [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
fn peel(value: &Type) -> (&Type, Vec<bool>) {
    let mut inner = value;
    let mut peeled = Vec::new();

    while let Some(referent) = inner.referent() {
        peeled.push(matches!(inner, Type::RefMut { .. }));
        inner = referent;
    }

    (inner, peeled)
}

/// The type a binding of `ty` has under `lens`, §6's reference rule.
///
/// `None` when any reference peeled is exclusive: [grammar.md] §6 says the
/// binding is "a reference" and does not say which kind, and whether the arm's
/// body may write through one decides whether a program is accepted ([warp#264]).
///
/// [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
/// [warp#264]: https://github.com/warp-lang/warp/issues/264
fn borrowed(ty: &Type, lens: &[bool]) -> Option<Type> {
    if lens.iter().any(|exclusive| *exclusive) {
        return None;
    }

    Some(
        lens.iter()
            .rev()
            .fold(ty.clone(), |referent, _| shared(&referent)),
    )
}

/// `path` followed by `steps`.
fn below(path: &[Step], steps: &[Step]) -> Vec<Step> {
    let mut below = path.to_vec();
    below.extend_from_slice(steps);
    below
}
