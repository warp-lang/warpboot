//! Composing two derivations onto the base, and refusing what does not compose.
//!
//! One side's edits land first — the base's, then the head's — which is the
//! order contract §3 reads a concurrent edit in: a patch is refused for the
//! later one when the item it was computed against has changed. Every refusal is
//! the contract's existing code for that condition, so the codes stay catalogued:
//!
//! - `WARP-E0502 expectation-mismatch` — the item is here and is not the tree the
//!   edit was computed from, which is what an item changed by both sides is.
//! - `WARP-E0501 unknown-item` — the edit names an ID no item has, which is what
//!   a birth the other side already made, or an edit beside the other side's
//!   deletion, meets.
//! - `WARP-E0505 name-in-use` — the birth's kind and name are already taken in
//!   its module.
//!
//! [contract §3]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

use super::diff::Edit;
use super::{Finding, Module};

/// Applies `edits` in order, returning one finding per edit that could not land.
pub(crate) fn apply(state: &mut Vec<Module>, edits: &[Edit]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for edit in edits {
        match place(state, &edit.id) {
            Some((module, at)) => {
                let span = edit
                    .after
                    .as_ref()
                    .map_or((0, 0), |item| super::span(&item.item));
                if let Some(expect) = &edit.expect {
                    if state[module].items[at].digest != *expect {
                        findings.push(Finding::conflict(&edit.module, &edit.id, &edit.name, span));
                        continue;
                    }
                } else {
                    findings.push(Finding::name_in_use(
                        &edit.module,
                        &edit.id,
                        &edit.name,
                        span,
                    ));
                    continue;
                }

                match &edit.after {
                    Some(item) => state[module].items[at] = item.clone(),
                    None => {
                        state[module].items.remove(at);
                    }
                }
            }
            None => match &edit.after {
                Some(item) if edit.expect.is_none() => {
                    let module = ensure(state, &edit.module);
                    state[module].items.push(item.clone());
                }
                _ => findings.push(Finding::unknown(&edit.module, &edit.id, &edit.name)),
            },
        }
    }
    findings
}

/// The module and index the ID is at, if a state holds it.
fn place(state: &[Module], id: &str) -> Option<(usize, usize)> {
    state.iter().enumerate().find_map(|(module, held)| {
        held.items
            .iter()
            .position(|item| item.id == id)
            .map(|at| (module, at))
    })
}

/// The index of the module path, creating an empty one where the state has none.
fn ensure(state: &mut Vec<Module>, path: &str) -> usize {
    if let Some(at) = state.iter().position(|module| module.path == path) {
        return at;
    }
    state.push(Module {
        path: path.to_owned(),
        items: Vec::new(),
    });
    state.len() - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge_check::Seeded;
    use crate::parser;

    fn item(name: &str) -> Seeded {
        let (file, diagnostics) = parser::parse_text(
            "a.warp",
            &format!(
                "module a

const {name}: Int = 0
"
            ),
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let item = file.items.into_iter().next().expect("one item");
        Seeded {
            id: format!("w1:{name}"),
            digest: format!("sha256:{name}"),
            name: name.to_owned(),
            item,
        }
    }

    fn module(path: &str, names: &[&str]) -> Module {
        Module {
            path: path.to_owned(),
            items: names.iter().map(|name| item(name)).collect(),
        }
    }

    #[test]
    fn a_birth_into_a_module_the_state_lacks_makes_the_module() {
        let mut state = vec![module("a", &["one"])];
        let edit = Edit {
            id: "w1:two".to_owned(),
            module: "b".to_owned(),
            name: "two".to_owned(),
            expect: None,
            after: Some(item("two")),
        };

        assert!(apply(&mut state, &[edit]).is_empty());
        assert_eq!(state.len(), 2);
        assert_eq!(state[1].path, "b");
        assert_eq!(state[1].items.len(), 1);
    }

    #[test]
    fn a_second_edit_to_one_item_is_refused_with_its_expectation() {
        let mut state = vec![module("a", &["one"])];
        let edit = Edit {
            id: "w1:one".to_owned(),
            module: "a".to_owned(),
            name: "one".to_owned(),
            expect: Some("sha256:elsewhere".to_owned()),
            after: Some(item("one")),
        };

        let findings = apply(&mut state, &[edit]);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "WARP-E0502");
        assert_eq!(state[0].items[0].digest, "sha256:one", "nothing landed");
    }

    #[test]
    fn a_birth_the_state_already_has_is_a_name_in_use() {
        let mut state = vec![module("a", &["one"])];
        let edit = Edit {
            id: "w1:one".to_owned(),
            module: "a".to_owned(),
            name: "one".to_owned(),
            expect: None,
            after: Some(item("one")),
        };

        let findings = apply(&mut state, &[edit]);
        assert_eq!(findings[0].code, "WARP-E0505");
        assert_eq!(state[0].items.len(), 1);
    }

    #[test]
    fn an_edit_beside_a_deletion_names_no_item() {
        let mut state = vec![module("a", &["one"])];
        let edit = Edit {
            id: "w1:gone".to_owned(),
            module: "a".to_owned(),
            name: "gone".to_owned(),
            expect: Some("sha256:gone".to_owned()),
            after: Some(item("gone")),
        };

        let findings = apply(&mut state, &[edit]);
        assert_eq!(findings[0].code, "WARP-E0501");
    }
}
