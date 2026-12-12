//! Whether a place still holds its value ([model.md] §2).
//!
//! §2's sentence is short and this unit is its whole consequence: "Passing or
//! assigning anything else **moves** it. Using the source after the move is
//! `WARP-E0201 use-after-move`, with a fix that inserts `.clone()`", and "there
//! are **no partial moves**: moving a field out of a struct is `WARP-E0202
//! partial-move`; clone the field instead".
//!
//! So the unit is a per-place state — a binding either holds its value or was
//! moved out of it — walked through the item's body. The state changes where a
//! *value* is produced from a place: a `let`'s initializer, a call's argument, an
//! operand, an assignment's value, a returned value, a block's value, and a
//! discarded expression statement. Every one of those is a position §2's sentence
//! names as moving, and every one of them is walked by [`walk`].
//!
//! A place that is only *read* does not move. A call's callee, a borrow's operand,
//! a `match`'s scrutinee, a `for`'s iterable and an index's base are read
//! positions: using a moved place there is still `WARP-E0201`, because the value
//! is used again, but the place is not moved a second time. Whether matching,
//! interpolating or iterating *should* move the place it reads is
//! [warp#267]'s question and the specification has not answered it, so no move is
//! recorded from any of them — and a silence is not an acceptance.
//!
//! **A copy is not a move.** §2's table is [`Type::is_copyable`], and a value that
//! copies leaves its place holding one. A place whose type the model does not
//! know is never moved: [`place::denote`] answers `None` for the shapes it does
//! not resolve, and a binding bound at an unknown type stays live. That is the
//! difference between this pass and a guess.
//!
//! **Branches and loops.** A place moved on one path and not on another is moved
//! on *some* path reaching the use, which is what the use has to be refused for;
//! each arm of a `match`, each side of an `if`, and a loop body joined with the
//! state before it are merged that way ([`Ctx::merge`]). A loop's body is walked
//! once, from the state before the loop, so a move made only on a second
//! iteration is not seen: the code after the loop is still refused, and a use
//! earlier in the body than the move is not. A `return`, a `break` and a
//! `continue` end the path they are on, so the statements after one are not
//! walked: they are unreachable, and refusing a use in them would be reporting
//! about code the program cannot run.
//!
//! **`clone`.** Both rows name `clone(…)` as the fix, and §6 makes a fix a
//! promise: applying it makes the diagnostic stop firing. For that to hold, the
//! argument of a `clone` call is a *read*, not a move — §2 defines `clone` as a
//! deep copy of a movable value, and a fix that consumed the value it copies would
//! leave the fixed program refused. So `E0201`'s fix clones the node that moved
//! the place (cloning the later use instead would clone a value that is already
//! gone, and would not stop the code firing), and `E0202`'s clones the field it
//! reads. The clone's own type is the builtin surface's question ([warpboot#83]),
//! not this pass's.
//!
//! What this pass does not report, and which issue owns it: a move in a pattern's
//! binding ([warpboot#96]), a move out through an index or a dereference
//! (`WARP-E0206`, [warpboot#85]), a move in an `example` block ([#134]), and a
//! field access resolved through another module ([#70]).
//!
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
//! [warp#267]: https://github.com/warp-lang/warp/issues/267
//! [warpboot#96]: https://github.com/warp-lang/warpboot/issues/96
//! [warpboot#83]: https://github.com/warp-lang/warpboot/issues/83
//! [warpboot#85]: https://github.com/warp-lang/warpboot/issues/85
//! [#134]: https://github.com/warp-lang/warpboot/issues/134
//! [#70]: https://github.com/warp-lang/warpboot/issues/70

use std::collections::{BTreeMap, BTreeSet};

use crate::check::calls::lower;
use crate::diagnostic::Diagnostic;
use crate::package::Module;
use crate::printer::NodePath;
use crate::printer::{self, Printed, Step};
use crate::tree::{Fn, Item, TypeParam};
use crate::types::Type;

mod expr;
mod fix;
mod place;
#[cfg(test)]
mod tests;
mod walk;

/// `WARP-E0201 use-after-move` ([diagnostics.md] §3).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(super) const USE_AFTER_MOVE: (&str, &str) = ("WARP-E0201", "use-after-move");
/// `WARP-E0202 partial-move` ([diagnostics.md] §3).
pub(super) const PARTIAL_MOVE: (&str, &str) = ("WARP-E0202", "partial-move");

/// One binding, and whether it still holds its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Slot {
    /// The type it is bound at, when the model knows it.
    pub ty: Option<Type>,
    /// Whether a value is still there.
    pub holds: Holds,
}

impl Slot {
    /// A binding that holds a value of `ty`.
    fn live(ty: Option<Type>) -> Self {
        Self {
            ty,
            holds: Holds::Live,
        }
    }
}

/// What a binding holds ([model.md] §2).
///
/// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Holds {
    /// The place holds its value: nothing moved it, or it was assigned one.
    Live,
    /// The place was moved out of. `at` names the node that moved it when exactly
    /// one node can have, which is what a clone can be inserted at; `None` when a
    /// merge left more than one.
    Moved { at: Option<NodePath> },
}

/// One block's bindings, which a branch's state is taken and put back through.
type Scope = BTreeMap<String, Slot>;

/// Every `WARP-E0201` and `WARP-E0202` a module's items produce ([model.md] §2).
///
/// The unit is the item, like the rest of the checker: the span is into the
/// item's printed form ([contract §6]), and `only` narrows as it does everywhere.
///
/// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
/// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
pub(super) fn check(module: &Module, only: &BTreeSet<&str>) -> Vec<Diagnostic> {
    let path: Vec<String> = module.path.split("::").map(str::to_owned).collect();
    let table = place::Table::of(module, &path);

    let mut diagnostics = Vec::new();
    for assigned in &module.items {
        if !selected(only, &assigned.id) {
            continue;
        }
        let Item::Fn(function) = &assigned.item else {
            continue;
        };

        let printed = printer::item_with_spans(&assigned.item);
        let mut context = Ctx::new(
            &path,
            &table,
            &printed,
            &assigned.item,
            &assigned.id,
            function,
        );

        let returns = context.returns.clone();
        walk::block(
            &mut context,
            &function.body,
            &[Step::field("body")],
            Some(&returns),
        );
        diagnostics.extend(context.diagnostics);
    }

    diagnostics
}

/// Whether a client asked about the item with this ID ([contract §5]).
///
/// [contract §5]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
fn selected(only: &BTreeSet<&str>, id: &str) -> bool {
    only.is_empty() || only.contains(id)
}

/// One item being checked: its module's table, its printed form, and its names.
pub(super) struct Ctx<'a> {
    /// The module path the item is written in, segment by segment (§10).
    module: &'a [String],
    /// What the module declares, as a field access and a callee read it.
    table: &'a place::Table,
    /// The item's printed form, where a diagnostic's span is measured ([§6]).
    ///
    /// [§6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
    printed: &'a Printed,
    /// The item being checked, which a fix edits ([`fix`]).
    item: &'a Item,
    /// The item's ID, which every span here names ([decision 0005]).
    ///
    /// [decision 0005]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0005-a-span-names-an-item-or-a-file.md
    id: &'a str,
    /// The type parameters the item declares, which its body may name (§5).
    type_params: Vec<String>,
    /// The type the item returns, which a `return` and the body's value have.
    returns: Type,
    /// The bindings in scope, innermost last.
    scopes: Vec<Scope>,
    /// Every diagnostic, in the order the walk produced them.
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Ctx<'a> {
    fn new(
        module: &'a [String],
        table: &'a place::Table,
        printed: &'a Printed,
        item: &'a Item,
        id: &'a str,
        function: &Fn,
    ) -> Self {
        let type_params = type_params(&function.type_params);
        let mut base = BTreeMap::new();
        for param in &function.params {
            let ty = lower::ty(&param.ty, module, &type_params);
            base.insert(param.name.clone(), Slot::live(Some(ty)));
        }

        Self {
            module,
            table,
            printed,
            item,
            id,
            returns: lower::ty(&function.returns, module, &type_params),
            type_params,
            scopes: vec![base],
            diagnostics: Vec::new(),
        }
    }

    /// The module path the item is written in, segment by segment (§10).
    pub(super) fn module(&self) -> &[String] {
        self.module
    }

    /// The type parameters the item declares (§5).
    pub(super) fn type_params(&self) -> &[String] {
        &self.type_params
    }

    /// What the module declares, as a field access and a callee read it.
    fn table(&self) -> &place::Table {
        self.table
    }

    /// The binding `name` names here, innermost scope first.
    pub(super) fn slot(&self, name: &str) -> Option<&Slot> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    /// Where `name` was moved, when it was: the node that moved it, or `None`
    /// when more than one node can have.
    pub(super) fn moved_at(&self, name: &str) -> Option<Option<NodePath>> {
        match &self.slot(name)?.holds {
            Holds::Live => None,
            Holds::Moved { at } => Some(at.clone()),
        }
    }

    /// Binds `name` at the innermost scope, holding a value of `ty`.
    pub(super) fn bind(&mut self, name: &str, ty: Option<Type>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), Slot::live(ty));
        }
    }

    /// Binds every name `pattern` introduces, each with no known type.
    ///
    /// What a binding means needs the scrutinee's type, which is
    /// [warpboot#96](https://github.com/warp-lang/warpboot/issues/96)'s; in scope
    /// so nothing of the same name resolves past it, and untyped so nothing it is
    /// bound to is moved here.
    pub(super) fn bind_pattern(&mut self, pattern: &crate::tree::Pattern) {
        use crate::tree::Pattern;

        match pattern {
            Pattern::Bind(name) => self.bind(name, None),
            Pattern::Tuple(items) => {
                for item in items {
                    self.bind_pattern(item);
                }
            }
            Pattern::Variant { fields, .. } => {
                for (_, field) in fields.iter().flatten() {
                    if let Some(field) = field {
                        self.bind_pattern(field);
                    }
                }
            }
            Pattern::Wild | Pattern::Lit(_) => {}
        }
    }

    /// Moves the value out of `name`, at the node `path` names.
    pub(super) fn moved(&mut self, name: &str, path: &[Step]) {
        if let Some(slot) = self.scope_mut(name) {
            slot.holds = Holds::Moved {
                at: Some(path.to_vec()),
            };
        }
    }

    /// Puts a value back into `name`, which is what an assignment does.
    pub(super) fn revive(&mut self, name: &str) {
        if let Some(slot) = self.scope_mut(name) {
            slot.holds = Holds::Live;
        }
    }

    fn scope_mut(&mut self, name: &str) -> Option<&mut Slot> {
        for scope in self.scopes.iter_mut().rev() {
            if scope.contains_key(name) {
                return scope.get_mut(name);
            }
        }
        None
    }

    pub(super) fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    pub(super) fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    /// The state of every binding now, which a branch is walked from and joined
    /// back into.
    pub(super) fn snapshot(&self) -> Vec<Scope> {
        self.scopes.clone()
    }

    /// Puts `state` back, which is how each branch is walked from the same one.
    pub(super) fn restore(&mut self, state: &[Scope]) {
        self.scopes = state.to_vec();
    }

    /// Joins the states every path into this point can arrive in ([`Holds`]).
    ///
    /// A place moved on any of them is moved here: a use after the join is a use
    /// that one path has already moved, which is what the refusal is about. The
    /// first state is the one the branches started from, which is included for a
    /// loop that may not run and a `match` that may match no arm.
    pub(super) fn merge(&mut self, states: &[Vec<Scope>]) {
        let Some(before) = states.first() else {
            return;
        };

        let mut merged = before.clone();
        for (at, scope) in merged.iter_mut().enumerate() {
            for (name, slot) in scope.iter_mut() {
                let arriving: Vec<&Slot> = states
                    .iter()
                    .filter_map(|state| state.get(at)?.get(name))
                    .collect();

                slot.holds = join(&arriving);
                if slot.ty.is_none() {
                    slot.ty = arriving.iter().find_map(|slot| slot.ty.clone());
                }
            }
        }

        self.scopes = merged;
    }

    /// `WARP-E0201` at the node `path` names, for a place moved at `at`.
    fn use_after_move(&mut self, path: &[Step], at: Option<NodePath>) {
        let Some(range) = self.printed.span(path) else {
            return;
        };

        let mut diagnostic = Diagnostic::in_item(
            USE_AFTER_MOVE.0,
            USE_AFTER_MOVE.1,
            self.id,
            range.start,
            range.end,
        );
        if let Some(fix) = at.and_then(|at| fix::clone(self.item, self.id, &at)) {
            diagnostic = diagnostic.with_fix(fix);
        }

        self.diagnostics.push(diagnostic);
    }

    /// `WARP-E0202` at the field `path` names, with the field's clone as its fix.
    fn partial_move(&mut self, path: &[Step]) {
        let Some(range) = self.printed.span(path) else {
            return;
        };

        let mut diagnostic = Diagnostic::in_item(
            PARTIAL_MOVE.0,
            PARTIAL_MOVE.1,
            self.id,
            range.start,
            range.end,
        );
        if let Some(fix) = fix::clone(self.item, self.id, path) {
            diagnostic = diagnostic.with_fix(fix);
        }

        self.diagnostics.push(diagnostic);
    }
}

/// The state of one binding across every path that arrives.
fn join(arriving: &[&Slot]) -> Holds {
    let mut site: Option<NodePath> = None;
    let mut moved = false;
    let mut many = false;

    for slot in arriving {
        let Holds::Moved { at } = &slot.holds else {
            continue;
        };
        moved = true;

        match at {
            None => many = true,
            Some(at) => match &site {
                None => site = Some(at.clone()),
                Some(found) if found == at => {}
                Some(_) => many = true,
            },
        }
    }

    if !moved {
        return Holds::Live;
    }

    Holds::Moved {
        at: if many { None } else { site },
    }
}

/// `path` followed by `steps`.
pub(super) fn below(path: &[Step], steps: &[Step]) -> Vec<Step> {
    let mut below = path.to_vec();
    below.extend_from_slice(steps);
    below
}

/// The type parameters an item declares, by name (§5).
fn type_params(declared: &[TypeParam]) -> Vec<String> {
    declared
        .iter()
        .filter_map(|param| match param {
            TypeParam::Type(name) => Some(name.clone()),
            TypeParam::Lifetime(_) => None,
        })
        .collect()
}
