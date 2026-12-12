//! Checking a call: its effects, its count, then its types ([types.md] §3, §7;
//! [model.md] §9).
//!
//! §9's effect subset comes first and is the one question here that needs no type:
//! the callee's declared effects must be within the calling item's own, and one
//! that is not is `WARP-E0132 effect-not-declared` ([`effects`]).
//!
//! §3 says a call supplies one argument per parameter, each at that parameter's
//! type: an argument count that is not the type's is `WARP-E0103
//! argument-count-mismatch`, and an argument of another type is `WARP-E0101
//! type-mismatch`. The two are one condition each and never each other: a call
//! with the wrong number of arguments reports the count and no per-argument
//! type, because which argument was added or left out is not derivable
//! ([diagnostics.md] §3), and a call with the right count reports each argument
//! whose type is not its parameter's.
//!
//! §7 adds the same comparison inside arithmetic ("between values of the same
//! type, so `Int + U32` is `WARP-E0101`"), and §3 names the positions a type is
//! required in. The five this module checks are the five the code's row names:
//! an argument, a return value, a `let` annotation's initializer, a condition,
//! and an operand of §7's arithmetic. A contract clause is the same code in a
//! sixth position and is not here (warpboot#88), and §6 adds a seventh with no
//! expression in it at all: the type a pattern's literal must have is the
//! scrutinee's ([`patterns`]).
//!
//! §7's other half is the literal: an integer literal is untyped until its
//! context fixes it, and a literal outside the range of the type it was given is
//! `WARP-E0203 literal-out-of-range`. What fixes one is a position that writes a
//! type, so it is [`expr::type_in`]'s answer and [`literals`] checks the value
//! against it; an operand of a binary operator is not such a position until
//! warp#245 decides whether the other operand is ([`literals`] says why). A
//! string literal is the other way round: `&String`, or `String` when it
//! interpolates ([decision 0020]), is what §7 reads its text as, so no position
//! decides it and `E0101` reports one where an owned `String` is required.
//!
//! [decision 0020]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0020-a-string-literal-borrows-a-string.md
//!
//! **What a position does not know is not a diagnostic.** Typing is as complete
//! as the model is: a field, an index, `.len`, `try`, a struct or error literal,
//! a `match`, and a path that names another module are the place and resolution
//! units (warpboot#70, #83); a signature that names a type parameter needs
//! inference (warpboot#81). Each of those answers `None`, and a position whose
//! found or expected type is unknown reports nothing rather than a guess. That is
//! also why no case at the pin changes its answer: an example that uses a
//! construct this module cannot type is silent, not newly wrong.
//!
//! A type is unknown, and no `E0101` is reported for it, when it names a declared
//! type this module does not declare ([`lower::known`]). A name that denotes no
//! type is `WARP-E0102 unresolved-name`'s condition and not this check's, and a
//! comparison against a name nobody has resolved would report one mistake with
//! the other code's message. The pinned corpus spells the unit type `Unit`, which
//! the model spells `()` (warp#208) and the pin move rewrites, so the rule is
//! also what keeps `-> Unit { () }` from being read as a mismatch — the corpus is
//! the evidence that the spelling is not this check's to interpret.
//!
//! **A callee is named by the item the checker can see.** Resolution here is the
//! same-module case of §10's path rule — a local in scope, then an item this
//! module declares — because that is the case no visibility rule and no `std`
//! stands in front of (warpboot#70 owns the rest). `E0103` carries the callee as
//! an item ID, which is the shape [contract §6] gives `callee` and what survives
//! a rename; a call through a binding names no item, so a wrong count through one
//! reports nothing.
//!
//! The span is the node's own range in the item's printed form, taken from the
//! printer's offset map ([contract §6], [identity.md] §8): the argument for an
//! argument, the operand for an operand, the call for a count.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::package::{Assigned, Module};
use crate::printer::{self, Printed, Step};
use crate::tree::{Effect, Expr, Fn, Item, Param, Ty, TypeParam};
use crate::types::Type;

mod cast;
mod effects;
mod expr;
mod literals;
mod lower;
mod patterns;
mod walk;

#[cfg(test)]
mod tests;

/// `WARP-E0101 type-mismatch` ([diagnostics.md] §3).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(super) const TYPE_MISMATCH: &str = "WARP-E0101";
/// The template `WARP-E0101` carries.
pub(super) const TYPE_TEMPLATE: &str = "type-mismatch";
/// `WARP-E0103 argument-count-mismatch` ([diagnostics.md] §3).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(super) const ARGUMENT_COUNT: &str = "WARP-E0103";
/// The template `WARP-E0103` carries.
pub(super) const COUNT_TEMPLATE: &str = "argument-count-mismatch";

/// One item this module declares, as a call needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Signature {
    /// A function or primitive: its ID, its parameters in order, what it
    /// returns, and the effects it declares ([model.md] §9).
    ///
    /// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
    Function {
        id: String,
        params: Vec<Type>,
        returns: Type,
        effects: Vec<Effect>,
    },
    /// A constant: the type it declares.
    Value(Type),
}

/// The items one module declares, by name, with the types they are written with.
///
/// §10 makes a path resolve from the referring module, and a one-segment path
/// names an item of that module; this is the table that answers for the module
/// being checked. What it does not hold — another module's `pub` items, `std`,
/// and visibility — is warpboot#70's table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Index {
    /// The module path, segment by segment (§10).
    module: Vec<String>,
    /// What each value name this module declares denotes.
    items: BTreeMap<String, Signature>,
    /// The type and error names this module declares, which a written type may
    /// name (§4).
    types: BTreeSet<String>,
    /// What those declarations hold, which a pattern's fields are typed from (§6).
    shapes: patterns::Shapes,
}

impl Index {
    /// The table of `module`, read from the items the package assigned to it.
    pub(super) fn of(module: &Module) -> Self {
        let path: Vec<String> = module.path.split("::").map(str::to_owned).collect();
        let mut items = BTreeMap::new();
        let mut types = BTreeSet::new();
        let shapes = patterns::Shapes::of(module);

        for assigned in &module.items {
            if matches!(assigned.item, Item::Type(_) | Item::Error(_)) {
                types.insert(assigned.item.name().to_owned());
            }

            let signature = match &assigned.item {
                Item::Fn(function) => signature(
                    &path,
                    &assigned.id,
                    &function.type_params,
                    &function.params,
                    &function.returns,
                    &function.effects,
                ),
                Item::Primitive(function) => signature(
                    &path,
                    &assigned.id,
                    &function.type_params,
                    &function.params,
                    &function.returns,
                    &function.effects,
                ),
                Item::Const(value) => Signature::Value(lower::ty(&value.ty, &path, &[])),
                _ => continue,
            };

            items.insert(assigned.item.name().to_owned(), signature);
        }

        Self {
            module: path,
            items,
            types,
            shapes,
        }
    }

    /// The module path the table is for (§10).
    fn module(&self) -> &[String] {
        &self.module
    }
}

/// A function's signature, lowered in the module it is written in.
fn signature(
    module: &[String],
    id: &str,
    declared: &[TypeParam],
    params: &[Param],
    returns: &Ty,
    effects: &[Effect],
) -> Signature {
    let names = type_params(declared);

    Signature::Function {
        id: id.to_owned(),
        params: params
            .iter()
            .map(|param| lower::ty(&param.ty, module, &names))
            .collect(),
        returns: lower::ty(returns, module, &names),
        effects: effects.to_vec(),
    }
}

/// The type parameters an item declares, by name (§5).
fn type_params(params: &[TypeParam]) -> Vec<String> {
    params
        .iter()
        .filter_map(|param| match param {
            TypeParam::Type(name) => Some(name.clone()),
            TypeParam::Lifetime(_) => None,
        })
        .collect()
}

/// Checks one item of a module its [`Index`] was built from.
///
/// The unit is the item ([toolchain-api.md] §5): every diagnostic it produces
/// names it in `item` and carries offsets into its printed form, and an item
/// with nothing to check returns nothing.
///
/// [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
pub(super) fn check(index: &Index, assigned: &Assigned) -> Vec<Diagnostic> {
    let Item::Fn(function) = &assigned.item else {
        return Vec::new();
    };

    let printed = printer::item_with_spans(&assigned.item);
    let mut context = Ctx::new(index, &printed, &assigned.id, &assigned.item, function);
    let returns = context.returns.clone();

    walk::block(
        &mut context,
        &function.body,
        &[Step::field("body")],
        Some(&returns),
    );
    context.diagnostics
}

/// One item being checked: its module's table, its printed form, and its names.
pub(super) struct Ctx<'a> {
    index: &'a Index,
    printed: &'a Printed,
    id: &'a str,
    item: &'a Item,
    /// The type parameters the item declares, which its body may name (§5).
    params: Vec<String>,
    /// The type the item returns, which a `return` and the body's value must be.
    returns: Type,
    /// The effects the item declares, which every call its body makes must be
    /// within ([model.md] §9).
    ///
    /// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
    effects: Vec<Effect>,
    /// The names in scope, innermost last: a binding and its type, or `None` when
    /// the binding is in scope and its type is not known.
    scopes: Vec<BTreeMap<String, Option<Type>>>,
    /// Every diagnostic, in the order the walk produced them.
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Ctx<'a> {
    fn new(
        index: &'a Index,
        printed: &'a Printed,
        id: &'a str,
        item: &'a Item,
        function: &Fn,
    ) -> Self {
        let params = type_params(&function.type_params);
        let mut base = BTreeMap::new();
        for param in &function.params {
            base.insert(
                param.name.clone(),
                Some(lower::ty(&param.ty, index.module(), &params)),
            );
        }

        Self {
            index,
            printed,
            id,
            item,
            returns: lower::ty(&function.returns, index.module(), &params),
            effects: function.effects.clone(),
            params,
            scopes: vec![base],
            diagnostics: Vec::new(),
        }
    }

    /// The module path the item is written in, segment by segment (§10).
    fn module(&self) -> &[String] {
        self.index.module()
    }

    /// The type `name` has here, or `None` when nothing known binds it.
    ///
    /// A binding shadows an item of the module whatever the binding's type is, so
    /// a `for` binding or an arm's field that is not typed yet stops the search
    /// rather than falling through to an item of the same name.
    fn lookup(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(bound) = scope.get(name) {
                return bound.clone();
            }
        }

        match self.index.items.get(name) {
            Some(Signature::Function {
                params, returns, ..
            }) => Some(Type::Fn {
                params: params.clone(),
                returns: Box::new(returns.clone()),
            }),
            Some(Signature::Value(ty)) => Some(ty.clone()),
            None => None,
        }
    }

    /// The function `callee` names, its ID and the effects it declares, when it
    /// names one this module declares.
    ///
    /// `E0103` carries the callee as an item ID, in the shape [contract §6] gives
    /// `callee` for `E0132`, and an ID survives the rename a name does; `E0132`
    /// reads the same function's declared effects. A callee that is a binding —
    /// a local of `fn` type — names no item, so neither code has anything to
    /// carry through one and neither is reported.
    ///
    /// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
    fn callee<'b>(&'b self, callee: &Expr) -> Option<(&'b str, &'b [Effect])> {
        let name = match callee {
            Expr::Name(name) => name.as_str(),
            Expr::Path(segments) if segments.len() == 1 => segments[0].as_str(),
            _ => return None,
        };

        if self.scopes.iter().any(|scope| scope.contains_key(name)) {
            return None;
        }

        match self.index.items.get(name) {
            Some(Signature::Function { id, effects, .. }) => {
                Some((id.as_str(), effects.as_slice()))
            }
            _ => None,
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    /// Binds `name`, at the innermost scope, to the type it has when one is known.
    fn bind(&mut self, name: &str, ty: Option<Type>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), ty);
        }
    }

    /// Reports `found` where `expected` is required, when both are known types
    /// ([`lower::known`]) and `expected` does not accept `found`.
    fn compare(&mut self, found: Option<&Type>, expected: &Type, path: &[Step]) {
        let Some(found) = found else {
            return;
        };
        if !lower::known(expected, self.module(), &self.index.types)
            || !lower::known(found, self.module(), &self.index.types)
        {
            return;
        }
        if accepts(expected, found) {
            return;
        }

        self.mismatch(expected, found, path);
    }

    /// `WARP-E0101`, with the cast a fix promises where §7 gives one.
    fn mismatch(&mut self, expected: &Type, found: &Type, path: &[Step]) {
        let Some(diagnostic) = self.mismatch_object(expected, found, path) else {
            return;
        };

        let diagnostic = match cast::fix(self, path, found, expected) {
            Some(fix) => diagnostic.with_fix(fix),
            None => diagnostic,
        };

        self.diagnostics.push(diagnostic);
    }

    /// `WARP-E0101` in a pattern, which offers no fix.
    ///
    /// §7's repair is a cast inserted into an expression, and a pattern is not
    /// one: `match code { "ok" => … }` over an `Int` is not repaired by writing a
    /// cast, so the object is the code, the template, the two types, and the
    /// literal's span with no `fix`. The cast a fix would write is the same one
    /// §7 joins the two types with, so offering it would promise a repair that
    /// does not exist.
    fn mismatch_in_pattern(&mut self, expected: &Type, found: &Type, path: &[Step]) {
        let Some(diagnostic) = self.mismatch_object(expected, found, path) else {
            return;
        };

        self.diagnostics.push(diagnostic);
    }

    /// The `WARP-E0101` object without its fix, which each caller decides.
    fn mismatch_object(&self, expected: &Type, found: &Type, path: &[Step]) -> Option<Diagnostic> {
        let range = self.printed.span(path)?;
        Some(
            Diagnostic::in_item(
                TYPE_MISMATCH,
                TYPE_TEMPLATE,
                self.id,
                range.start,
                range.end,
            )
            .types(expected.render(self.module()), found.render(self.module())),
        )
    }

    /// `WARP-E0103` at the call `path` names, for the callee `id` names.
    fn argument_count(&mut self, id: &str, given: usize, takes: usize, path: &[Step]) {
        let Some(range) = self.printed.span(path) else {
            return;
        };

        self.diagnostics.push(Diagnostic::item_with_params(
            ARGUMENT_COUNT,
            COUNT_TEMPLATE,
            self.id,
            range.start,
            range.end,
            vec![
                ("callee", id.to_owned()),
                ("takes", takes.to_string()),
                ("given", given.to_string()),
            ],
        ));
    }
}

/// Whether `expected` accepts a value of type `found`.
///
/// Equality is §4's nominal identity, and a union accepts any one of its arms,
/// because a value of the union is a value of one of them ([decision 0002]). A
/// union where a single type is required is not accepted: only `try` and a
/// `match` take an error apart, and neither is typed here.
///
/// [decision 0002]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0002-error-cases-in-the-return-type.md
fn accepts(expected: &Type, found: &Type) -> bool {
    if expected == found {
        return true;
    }

    match expected {
        Type::Union(arms) => arms.iter().any(|arm| accepts(arm, found)),
        _ => false,
    }
}
