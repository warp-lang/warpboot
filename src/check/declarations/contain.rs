//! `WARP-E0301 recursive-type`: a declared type that contains itself without
//! indirection ([types.md] §4).
//!
//! The condition is a cycle in the containment graph, not in a single field:
//! `type A { b: B }` with `type B { a: A }` makes each of the two contain itself,
//! and `type Node { next: Node }` is the one-node case. So the graph is built for
//! the package once and each type in a cycle is reported at every field of its
//! own whose type returns to it — the field is where the indirection that §4
//! requires could have been written.
//!
//! What an edge is, and what stops one, is [`super::contained`]'s: `List<…>`,
//! `Map<…>` and a reference are indirection, a declared type's arguments are
//! erased rather than substituted (§5), and a `fn` type is neither (§4 does not
//! name one; [`super`] carries the argument and [warp#240] asks).
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [warp#240]: https://github.com/warp-lang/warp/issues/240

use std::collections::BTreeSet;

use crate::diagnostic::Diagnostic;
use crate::printer;
use crate::tree::Ty;

use super::{Declared, RECURSIVE_TYPE, at, is_collection, is_param, resolve};

/// Every `E0301` the package's `type` items produce.
pub(super) fn check(declared: &[Declared<'_>], only: &BTreeSet<&str>) -> Vec<Diagnostic> {
    let edges: Vec<BTreeSet<usize>> = declared
        .iter()
        .map(|candidate| {
            candidate
                .fields
                .iter()
                .flat_map(|field| {
                    contained(field.ty, candidate.module, &candidate.params, declared)
                })
                .collect()
        })
        .collect();

    let mut diagnostics = Vec::new();

    for (index, candidate) in declared.iter().enumerate() {
        if !candidate.recursive || !super::selected(only, &candidate.item.id) {
            continue;
        }

        let printed = printer::item_with_spans(&candidate.item.item);
        for field in &candidate.fields {
            let direct = contained(field.ty, candidate.module, &candidate.params, declared);
            if !direct
                .iter()
                .any(|&next| next == index || reaches(next, index, &edges))
            {
                continue;
            }

            if let Some(diagnostic) = at(&printed, &field.path, RECURSIVE_TYPE, &candidate.item.id)
            {
                diagnostics.push(diagnostic);
            }
        }
    }

    diagnostics
}

/// Every declared type a written type contains without indirection.
///
/// `List<…>` and `Map<…>` stop the walk because they own heap storage, and a
/// reference stops it for §3's reason; those three are the whole of §4's
/// indirection. A tuple and a union do contain their members, so they are
/// walked, and a declared type's arguments are not — §5's recursion through a
/// parameter is legal precisely because checking does not substitute them.
pub(super) fn contained(
    ty: &Ty,
    module: &str,
    params: &[&str],
    declared: &[Declared<'_>],
) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    walk(ty, module, params, declared, &mut found);
    found
}

fn walk(
    ty: &Ty,
    module: &str,
    params: &[&str],
    declared: &[Declared<'_>],
    found: &mut BTreeSet<usize>,
) {
    match ty {
        Ty::Named { path, .. } => {
            if is_collection(path) || is_param(path, params) {
                return;
            }
            if let Some(index) = resolve(module, path, declared) {
                found.insert(index);
            }
        }
        Ty::Tuple(items) | Ty::Union(items) => {
            for item in items {
                walk(item, module, params, declared, found);
            }
        }
        Ty::Ref { .. } | Ty::RefMut { .. } | Ty::Fn { .. } | Ty::Prim(_) | Ty::Unit => {}
    }
}

/// Whether `target` is reachable from `from` through the graph.
fn reaches(from: usize, target: usize, edges: &[BTreeSet<usize>]) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![from];

    while let Some(next) = pending.pop() {
        if next == target {
            return true;
        }
        if !seen.insert(next) {
            continue;
        }
        pending.extend(edges[next].iter().copied());
    }

    false
}
