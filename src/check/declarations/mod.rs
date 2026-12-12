//! What a declaration must satisfy: §4's refusal of a type that contains itself,
//! and §6's demand that a `Map`'s key be hashable.
//!
//! Both are properties of what an item writes, not of what its body does, so
//! neither needs an expression's type and both are read from the items a package
//! already holds. The unit is the item, like the rest of the checker: the span of
//! either code is offsets into the item's printed form ([contract §6]), so a
//! rename or a move cannot move it.
//!
//! **[`E0301`](contain) is about `type` items.** An edge from a declared type to
//! another exists when a field's type mentions it at a position that is not
//! indirection, and §4 names exactly three: `List<…>`, `Map<…>`, and a reference.
//! A type in a cycle is reported once per field whose type reaches it back.
//! §4's sentence names `type`, so an `error` item that contains itself is not
//! reported: whether `error` is a declared type for the recursion rule is
//! [warp#242]'s question, and a silence is not an answer to it. Three boundaries
//! are this module's rather than §4's, and all three are stated so they can be
//! argued with:
//!
//! - **A declared type's arguments are erased, not substituted.** That is §5's
//!   "recursion through a generic parameter is legal; checking terminates because
//!   instantiation is not monomorphized during checking", read over the graph: in
//!   `type Node { next: Box<Node> }` with `type Box<A> { a: A }` the edge is
//!   `Node -> Box`, `Box`'s field is a parameter, and the walk stops.
//! - **A tuple and a union are walked, because a value of either holds the
//!   member's value.** §4 does not name them, and unlike a function value they
//!   are not a pointer to code, so `type T { p: (T, U32) }` is the same mistake
//!   as `type Node { next: Node }`.
//! - **A `fn` type's parameters and return are not containment.** §4 lists
//!   `List`, `Map` and a reference as indirection and says nothing about a
//!   function value, which holds code rather than a value of the type, so
//!   `type T { cb: fn(T) -> Int }` is not reported ([warp#240]). Whether a
//!   function type is indirection or neither is the specification's to say.
//!
//! **[`E0302`](hashable) is about every item that writes a key.** §6 classifies
//! a primitive and a declared type; [decision 0021] adds that a type parameter is
//! not hashable and names the `fn` item that writes `Map<K, …>` in its signature
//! beside the `type` item, so the walk covers each kind of declaration that
//! writes a type: a `type`'s fields and variant fields, an `error`'s fields, a
//! `const`'s written type, and a function or primitive's parameters and return.
//! A local's annotation is a statement, not a declaration, and is not walked.
//!
//! What §6 leaves unclassified — a tuple, a reference, a union, `List<…>`,
//! `Map<…>`, and the unit type — is not guessed here: a key of one of those
//! forms, and a declared type with such a field, produces no diagnostic until
//! [warp#217] says what it is. That is a silence rather than an acceptance. A
//! function type is not in that list, because decision 0021 names
//! `Map<Holder, V>` beside `type Holder { cb: fn(Int) -> Int }` as `E0302`
//! itself. Three facts do follow from the sentences §6 and decision 0021 already
//! state, and all three are recorded because a reader can disagree cheaply:
//!
//! - A declared type with a parameter-typed field is not hashable: a parameter is
//!   not, and a declared type is hashable only when every field is. So
//!   `Map<Bag<U32>, V>` beside `type Bag<T> { t: T }` is `E0302`, because §5's
//!   uniform instantiation means the declaration cannot be accepted on the
//!   strength of the arguments a program happens to write.
//! - A recursive declared type is not hashable either, and its `E0301` is the
//!   report that matters; the hashability walk answers `unknown` at the cycle
//!   rather than a second diagnosis.
//! - `String` and `Bytes` are §2's primitives, so a declared type with one of
//!   them hashes: `type Bag { b: Bytes }` keys a `Map` (§6's "every primitive is
//!   hashable"). `#82`'s own example says the opposite and is wrong about the
//!   specification, and the issue carries the correction ([warpboot#82]).
//!
//! Neither object carries `message.params` or `types`: `diagnostics.json` gives
//! both codes no parameters and no fix, contract §6 allows `types` only where a
//! diagnosis compared two types, and the span — the key's node, or the field that
//! closes the cycle — is what names the offender ([warp#239] asks the
//! specification for a parameter carrying the key type, which `#82`'s text calls
//! for and the catalogue does not have).
//!
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [decision 0021]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0021-a-map-key-is-not-a-type-parameter.md
//! [warp#217]: https://github.com/warp-lang/warp/issues/217
//! [warp#239]: https://github.com/warp-lang/warp/issues/239
//! [warp#240]: https://github.com/warp-lang/warp/issues/240
//! [warp#242]: https://github.com/warp-lang/warp/issues/242
//! [warpboot#82]: https://github.com/warp-lang/warpboot/issues/82

use std::collections::BTreeSet;

use crate::diagnostic::Diagnostic;
use crate::package::{Assigned, Package};
use crate::printer::{self, NodePath, Printed, Step};
use crate::tree::{Item, Param, Ty, TypeItem, TypeParam};

mod contain;
mod hashable;
#[cfg(test)]
mod tests;

/// A declared type that contains itself without indirection ([types.md] §4).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
pub(super) const RECURSIVE_TYPE: (&str, &str) = ("WARP-E0301", "recursive-type");

/// A `Map` whose key type is not structurally hashable ([types.md] §6).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
pub(super) const UNHASHABLE_KEY: (&str, &str) = ("WARP-E0302", "unhashable-key");

/// One declared type: a `type` or an `error`, and the fields it writes.
pub(super) struct Declared<'a> {
    /// The module path the declaration is written in, which a bare name in its
    /// fields resolves against ([types.md] §10).
    ///
    /// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
    pub module: &'a str,
    /// The name it is declared with.
    pub name: &'a str,
    /// Its type parameters' names, in order; a lifetime is not one.
    pub params: Vec<&'a str>,
    /// Whether [`RECURSIVE_TYPE`] is this declaration's question: §4's rule is
    /// written about `type`.
    pub recursive: bool,
    /// Every field it declares: a struct's, an enum's over every variant, or an
    /// `error`'s.
    pub fields: Vec<DeclaredField<'a>>,
    /// The item that declares it, which a span names and a diagnostic prints.
    pub item: &'a Assigned,
}

/// One field of a declared type, and where its type sits in the item's text.
pub(super) struct DeclaredField<'a> {
    /// The field's written type.
    pub ty: &'a Ty,
    /// The path to that type node in the item's printed form ([contract §6]).
    ///
    /// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
    pub path: NodePath,
}

/// Every [`RECURSIVE_TYPE`] and [`UNHASHABLE_KEY`] finding a package holds,
/// among the items `only` names; an empty `only` names them all.
pub fn check(package: &Package, only: &BTreeSet<&str>) -> Vec<Diagnostic> {
    let declared = declared(package);

    let mut diagnostics = contain::check(&declared, only);
    diagnostics.extend(keys(package, &declared, only));
    diagnostics
}

/// Whether a client asked about the item with this ID ([contract §5]).
///
/// An item diagnostic answers exactly the items a request names, as the call
/// checks do; an empty `only` names every item.
///
/// [contract §5]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
fn selected(only: &BTreeSet<&str>, id: &str) -> bool {
    only.is_empty() || only.contains(id)
}

/// The declared types a package holds, in module and item order.
fn declared(package: &Package) -> Vec<Declared<'_>> {
    let mut declared = Vec::new();

    for module in package.modules() {
        for assigned in &module.items {
            let (params, recursive, fields) = match &assigned.item {
                Item::Type(item) => (params(&item.type_params), true, type_fields(item)),
                Item::Error(item) => (
                    Vec::new(),
                    false,
                    item.fields
                        .iter()
                        .enumerate()
                        .map(|(at, field)| DeclaredField {
                            ty: &field.ty,
                            path: field_path(&[], at),
                        })
                        .collect(),
                ),
                _ => continue,
            };

            declared.push(Declared {
                module: &module.path,
                name: assigned.item.name(),
                params,
                recursive,
                fields,
                item: assigned,
            });
        }
    }

    declared
}

/// Every `E0302` the package's declarations produce.
fn keys(package: &Package, declared: &[Declared<'_>], only: &BTreeSet<&str>) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();

    for module in package.modules() {
        for assigned in &module.items {
            if !selected(only, &assigned.id) {
                continue;
            }

            let params = item_params(&assigned.item);

            let mut maps = Vec::new();
            for (path, ty) in written(&assigned.item) {
                keys_of(&path, ty, &mut maps);
            }
            if maps.is_empty() {
                continue;
            }

            let printed = printer::item_with_spans(&assigned.item);
            for (path, key) in maps {
                let hashable = hashable::of(key, &module.path, &params, declared);
                if hashable == hashable::Hash::No {
                    if let Some(diagnostic) = at(&printed, &path, UNHASHABLE_KEY, &assigned.id) {
                        diagnostics.push(diagnostic);
                    }
                }
            }
        }
    }

    diagnostics
}

/// The one diagnostic a node of an item's printed form names.
///
/// `None` when the printer has no node at `path`, which is the one thing this
/// cannot invent: an item diagnostic's span is offsets into that item's printed
/// form, and a span the printer did not write is not one.
pub(super) fn at(
    printed: &Printed,
    path: &[Step],
    (code, template): (&'static str, &'static str),
    id: &str,
) -> Option<Diagnostic> {
    let range = printed.span(path)?;
    Some(Diagnostic::in_item(
        code,
        template,
        id,
        range.start,
        range.end,
    ))
}

/// The types an item writes, with the path to each in its printed form.
///
/// This is the declaration half of an item and only that: a body's annotations
/// and expressions are not here.
fn written(item: &Item) -> Vec<(NodePath, &Ty)> {
    let mut written = Vec::new();

    match item {
        Item::Type(declared) => {
            for (at, field) in declared.fields.iter().enumerate() {
                written.push((field_path(&[], at), &field.ty));
            }
            for (at, variant) in declared.variants.iter().enumerate() {
                for (in_variant, field) in variant.fields.iter().enumerate() {
                    let base = [Step::field("variants"), Step::index(at)];
                    written.push((field_path(&base, in_variant), &field.ty));
                }
            }
        }
        Item::Error(declared) => {
            for (at, field) in declared.fields.iter().enumerate() {
                written.push((field_path(&[], at), &field.ty));
            }
        }
        Item::Const(declared) => {
            written.push((vec![Step::field("ty")], &declared.ty));
        }
        Item::Fn(function) => signature(&mut written, &function.params, &function.returns),
        Item::Primitive(function) => {
            signature(&mut written, &function.params, &function.returns);
        }
        Item::Instruction(_) | Item::Skill(_) => {}
    }

    written
}

/// A signature's written types: each parameter's, then the return's.
fn signature<'a>(written: &mut Vec<(NodePath, &'a Ty)>, params: &'a [Param], returns: &'a Ty) {
    for (at, param) in params.iter().enumerate() {
        written.push((
            vec![Step::field("params"), Step::index(at), Step::field("ty")],
            &param.ty,
        ));
    }
    written.push((vec![Step::field("returns")], returns));
}

/// Where a field's type node sits in a declaration's printed form.
fn field_path(base: &[Step], at: usize) -> NodePath {
    let mut path = base.to_vec();
    path.push(Step::field("fields"));
    path.push(Step::index(at));
    path.push(Step::field("ty"));
    path
}

/// A `type`'s fields, a struct's or, for an enum, every variant's.
fn type_fields(item: &TypeItem) -> Vec<DeclaredField<'_>> {
    let mut fields = Vec::new();

    for (at, field) in item.fields.iter().enumerate() {
        fields.push(DeclaredField {
            ty: &field.ty,
            path: field_path(&[], at),
        });
    }
    for (at, variant) in item.variants.iter().enumerate() {
        for (in_variant, field) in variant.fields.iter().enumerate() {
            fields.push(DeclaredField {
                ty: &field.ty,
                path: field_path(&[Step::field("variants"), Step::index(at)], in_variant),
            });
        }
    }

    fields
}

/// Every key type a written type contains, with the path to each.
///
/// A `Map` inside a `List`, an argument, a tuple, a reference or a `fn` type is
/// still a key the declaration writes, so the walk goes everywhere the printer
/// writes a type node.
fn keys_of<'a>(path: &[Step], ty: &'a Ty, found: &mut Vec<(NodePath, &'a Ty)>) {
    if let Some(key) = collection_key(ty) {
        let mut at = path.to_vec();
        at.push(Step::field("args"));
        at.push(Step::index(0));
        found.push((at, key));
    }

    for (steps, child) in children(ty) {
        let mut at = path.to_vec();
        at.extend(steps);
        keys_of(&at, child, found);
    }
}

/// The type written inside `ty`, with the steps from `ty` to it.
///
/// The steps are the names the printer uses for §3's productions ([grammar.md]
/// §7), which is what makes the path a span the printer can answer.
///
/// [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
fn children(ty: &Ty) -> Vec<(Vec<Step>, &Ty)> {
    match ty {
        Ty::Named { args, .. } => args
            .iter()
            .enumerate()
            .map(|(at, arg)| (vec![Step::field("args"), Step::index(at)], arg))
            .collect(),
        Ty::Ref { ty, .. } | Ty::RefMut { ty, .. } => vec![(vec![Step::field("ty")], ty)],
        Ty::Tuple(items) => items
            .iter()
            .enumerate()
            .map(|(at, item)| (vec![Step::field("items"), Step::index(at)], item))
            .collect(),
        Ty::Fn { params, returns } => {
            let mut children: Vec<(Vec<Step>, &Ty)> = params
                .iter()
                .enumerate()
                .map(|(at, param)| (vec![Step::field("params"), Step::index(at)], param))
                .collect();
            children.push((vec![Step::field("returns")], returns));
            children
        }
        Ty::Union(arms) => arms
            .iter()
            .enumerate()
            .map(|(at, arm)| (vec![Step::field("arms"), Step::index(at)], arm))
            .collect(),
        Ty::Prim(_) | Ty::Unit => Vec::new(),
    }
}

/// The key type of a `Map`, when `ty` is one.
fn collection_key(ty: &Ty) -> Option<&Ty> {
    match ty {
        Ty::Named { path, args } if is_map(path) => args.first(),
        _ => None,
    }
}

/// Whether a written path names `List` or `Map` ([types.md] §6).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
pub(super) fn is_collection(path: &[String]) -> bool {
    path.len() == 1 && matches!(path[0].as_str(), "List" | "Map")
}

/// Whether a written path names `Map` ([types.md] §6).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
fn is_map(path: &[String]) -> bool {
    path.len() == 1 && path[0] == "Map"
}

/// Whether a written path names a type parameter of the item that writes it.
pub(super) fn is_param(path: &[String], params: &[&str]) -> bool {
    match path {
        [name] => params.contains(&name.as_str()),
        _ => false,
    }
}

/// The declared type a written path names, if the package declares one.
///
/// A bare name names something in the module it is written in and a path names
/// the module it spells ([types.md] §10, read as [`crate::references`] reads it:
/// there is no `use`, and a name is not searched for across modules).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
pub(super) fn resolve(module: &str, path: &[String], declared: &[Declared<'_>]) -> Option<usize> {
    let (name, rest) = path.split_last()?;
    let joined;
    let module = if rest.is_empty() {
        module
    } else {
        joined = rest.join("::");
        joined.as_str()
    };

    declared
        .iter()
        .position(|candidate| candidate.module == module && candidate.name == name)
}

/// The type parameters of a declaration, by name.
fn params(params: &[TypeParam]) -> Vec<&str> {
    params
        .iter()
        .filter_map(|param| match param {
            TypeParam::Type(name) => Some(name.as_str()),
            TypeParam::Lifetime(_) => None,
        })
        .collect()
}

/// The type parameters an item declares, by name.
fn item_params(item: &Item) -> Vec<&str> {
    match item {
        Item::Type(item) => params(&item.type_params),
        Item::Fn(item) => params(&item.type_params),
        Item::Primitive(item) => params(&item.type_params),
        _ => Vec::new(),
    }
}
