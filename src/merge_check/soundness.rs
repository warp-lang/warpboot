//! What a composed state has to hold before it can be called sound.
//!
//! Two conditions, both read from the contract rather than invented here:
//!
//! - **A retired item no surviving item names** — `WARP-E0507` in the state the
//!   change produces ([contract §4]). A side that deletes an item and a side that
//!   starts naming it compose into a package that no longer checks, and that is
//!   the collision the merge check exists to catch. Names are resolved against
//!   the base, where the deleted item is still declared, and looked for in the
//!   items the merge leaves behind ([decision 0010]).
//! - **No two items of one module share a kind and a name** — `WARP-E0505`'s
//!   condition ([identity.md] §3). Two branches that birth `fn helper` into one
//!   module derive one ID, so a merge that keeps both is refused here.
//!
//! [contract §4]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [decision 0010]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0010-a-rename-and-a-deletion-are-edits-of-their-own.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use std::collections::BTreeMap;

use crate::references::Names;

use super::report::Related;
use super::{Finding, Module, Tree, items_of};

/// Every module of `tree` that gives one ID to two items.
pub(crate) fn duplicate_ids(tree: &Tree) -> Vec<Finding> {
    let mut findings = Vec::new();
    for module in &tree.modules {
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for item in &module.items {
            *seen.entry(item.id.as_str()).or_default() += 1;
        }
        for (id, count) in seen {
            if count < 2 {
                continue;
            }
            let found = module.items.iter().find(|item| item.id == id);
            let name = found.map(|item| item.name.clone()).unwrap_or_default();
            let span = found.map_or((0, 0), |item| super::span(&item.item));
            findings.push(Finding::name_in_use(&module.path, id, &name, span));
        }
    }
    findings
}

/// A span: the first byte of an item's printed form and one past its last.
type Span = (usize, usize);

/// One finding per item the merge retires that a surviving item still names.
pub(crate) fn unreferenced(base: &[Module], produced: &[Module]) -> Vec<Finding> {
    let declared = items_of(base);
    let names = Names::new(&declared);
    let held = items_of(produced);

    // The item the reference resolves to, and who names it.
    let mut referred: BTreeMap<String, Vec<(String, Span)>> = BTreeMap::new();
    let alive: Vec<&str> = produced
        .iter()
        .flat_map(|module| module.items.iter().map(|item| item.id.as_str()))
        .collect();

    for (module, items) in &held {
        for (id, item) in items {
            for reference in names.of(module, item) {
                if alive.contains(&reference.item.as_str()) {
                    continue;
                }
                referred
                    .entry(reference.item)
                    .or_default()
                    .push((id.clone(), super::span(item)));
            }
        }
    }

    if referred.is_empty() {
        return Vec::new();
    }

    let mut findings = Vec::new();
    for (id, referrers) in referred {
        let found = base.iter().find_map(|module| {
            module
                .items
                .iter()
                .find(|item| item.id == id)
                .map(|item| (module.path.clone(), item))
        });
        let (module, name, span) = found.map_or_else(
            || (String::new(), String::new(), (0, 0)),
            |(path, item)| (path, item.name.clone(), super::span(&item.item)),
        );
        let mut finding = Finding::still_referenced(&module, &id, &name, span);
        let mut seen: Vec<String> = Vec::new();
        for (referring, span) in &referrers {
            if seen.contains(referring) {
                continue;
            }
            seen.push(referring.clone());
            finding.related.push(Related {
                item: referring.clone(),
                from: span.0,
                to: span.1,
            });
        }
        findings.push(finding);
    }
    findings
}
