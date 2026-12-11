//! Deriving one side's edits from two trees, and comparing two states.
//!
//! A derivation is 0004's step 2 — "derive the structural patches `O → A` and
//! `O → B` from the trees" — read as the contract's edits: an item whose tree
//! differs is a replacement that expects the base's digest, an item the side no
//! longer has is a removal, and an item the base did not have is a birth.
//! Matching is by ID, and the ID is the text's ([identity.md] §2), so a rename
//! is a removal and a birth rather than a rename: nothing in the three trees says
//! otherwise.
//!
//! The comparison with the merge commit is a comparison of trees, item by item
//! by digest. The printed text cannot be the unit: the printer writes items in
//! source order, and [identity.md] §6 says a move inside a file changes neither a
//! digest nor a revision, so a merge that only reorders items would fail a byte
//! comparison while the specification says nothing changed.
//!
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use std::collections::BTreeMap;

use super::{Difference, Module, Seeded};

/// One structural edit one side made to one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    /// The item's ID.
    pub(crate) id: String,
    /// The module the item is in, or was in when it was removed.
    pub(crate) module: String,
    /// The item's name, for a message and for a stable order.
    pub(crate) name: String,
    /// The digest the item had in the base, or `None` when this is a birth.
    pub(crate) expect: Option<String>,
    /// The item after the edit, or `None` when the edit removes it.
    pub(crate) after: Option<Seeded>,
}

/// Every item of a state, with the module it is in.
fn index(state: &[Module]) -> BTreeMap<&str, (&str, &Seeded)> {
    state
        .iter()
        .flat_map(|module| {
            module
                .items
                .iter()
                .map(move |item| (item.id.as_str(), (module.path.as_str(), item)))
        })
        .collect()
}

/// What `side` did to `base`, one edit per item it touched.
pub(crate) fn derive(base: &[Module], side: &[Module]) -> Vec<Edit> {
    let before = index(base);
    let after = index(side);
    let mut edits = Vec::new();

    for (id, (module, item)) in &after {
        let expect = match before.get(id) {
            Some((_, was)) if was.digest == item.digest => continue,
            Some((_, was)) => Some(was.digest.clone()),
            None => None,
        };
        edits.push(Edit {
            id: (*id).to_owned(),
            module: (*module).to_owned(),
            name: item.name.clone(),
            expect,
            after: Some((*item).clone()),
        });
    }

    for (id, (module, was)) in &before {
        if after.contains_key(id) {
            continue;
        }
        edits.push(Edit {
            id: (*id).to_owned(),
            module: (*module).to_owned(),
            name: was.name.clone(),
            expect: Some(was.digest.clone()),
            after: None,
        });
    }

    edits.sort_by(|left, right| {
        (&left.module, &left.name, &left.id).cmp(&(&right.module, &right.name, &right.id))
    });
    edits
}

/// Where the composed state and the merge commit's tree disagree.
///
/// A module one side has and the other does not is a difference of its own (no
/// item names it); inside a module, an item the two do not both hold with one
/// digest is a difference naming that item.
pub(crate) fn differ(composed: &[Module], merged: &[Module]) -> Vec<Difference> {
    let left: BTreeMap<&str, &Module> = composed
        .iter()
        .map(|module| (module.path.as_str(), module))
        .collect();
    let right: BTreeMap<&str, &Module> = merged
        .iter()
        .map(|module| (module.path.as_str(), module))
        .collect();

    let mut modules: Vec<&str> = left.keys().copied().chain(right.keys().copied()).collect();
    modules.sort_unstable();
    modules.dedup();

    let mut differences = Vec::new();
    for module in modules {
        let (Some(here), Some(there)) = (left.get(module), right.get(module)) else {
            differences.push(Difference {
                module: module.to_owned(),
                item: None,
            });
            continue;
        };

        let mut ids: Vec<&str> = here
            .items
            .iter()
            .map(|item| item.id.as_str())
            .chain(there.items.iter().map(|item| item.id.as_str()))
            .collect();
        ids.sort_unstable();
        ids.dedup();

        for id in ids {
            let one = here.items.iter().find(|item| item.id == id);
            let other = there.items.iter().find(|item| item.id == id);
            let same =
                matches!((one, other), (Some(one), Some(other)) if one.digest == other.digest);
            if !same {
                differences.push(Difference {
                    module: module.to_owned(),
                    item: Some(id.to_owned()),
                });
            }
        }
    }

    differences
}
