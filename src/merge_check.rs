//! `merge-check`: whether a merge is the merge of the two trees it joined.
//!
//! [Decision 0004] says the toolchain does not perform merges; it re-derives one.
//! For a merge commit whose parents are `A` and `B` and whose result is `M`, the
//! question is asked with four trees: the merge base `O`, the two sides `A` and
//! `B`, and the merge's own result `M`. This module derives each side's structural
//! edits from `O`, composes them, and answers whether the composition is
//! structurally sound and whether it is the tree `M` holds.
//!
//! Three readings are stated here rather than left implicit, because 0004 and the
//! contract together do not settle them (each is filed on the specification):
//!
//! - **Identity is the records'.** An item's ID is the name of the record that
//!   names it ([identity.md] §4), read from the `ids/` directory each tree
//!   carries; an item no live record names is unregistered and gets its birth
//!   ([identity.md] §2), and a live record that names no item of its own is
//!   `WARP-E0508` and makes the answer `incomplete` rather than a guess. Because
//!   the records are what tells two items apart, a rename is one item whose
//!   record moved its `name` — one edit, not a deletion beside a birth — which is
//!   what [identity.md] §8 says makes a merge checkable, and it is why a rename on
//!   one side and an edit on the other are refused rather than composed.
//! - **Composition is by item, and the base side's edits land first.** Two sides
//!   that touch one item do not compose (0004), and the second side's edit is the
//!   one refused (contract §3), so the refusal is the contract's own `E0502` for
//!   an edit whose expectation no longer holds. Edits that agree are refused all
//!   the same; whether they should compose is [warp#148].
//! - **The comparison is through printed trees.** 0004 says "print the result,
//!   and compare it byte for byte with the tree derived from `M`"; comparing
//!   against `M`'s text instead would fail any file the printer cannot reproduce,
//!   which is 19 of the pinned corpus's 27 files ([warp#147]).
//!
//! [Decision 0004]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0004-merges-are-verified-not-performed.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
//! [warp#147]: https://github.com/warp-lang/warp/issues/147
//! [warp#148]: https://github.com/warp-lang/warp/issues/148

mod compose;
mod diff;
mod report;
mod soundness;

pub use report::{Answer, Difference, ERRORS, Finding, INCOMPLETE, NOT_APPLICABLE, OK};

use std::io;
use std::path::{Path, PathBuf};

use crate::identity;
use crate::package::Package;
use crate::printer;
use crate::records;
use crate::tree::Item;

/// What a merge check is asked about: four trees, or three and no merge.
///
/// The names are 0004's: `common` is the merge base `O`, `ours` and `theirs` are
/// the merge commit's two parents `A` and `B`, and `merge` is its result `M`.
/// None of them is derivable from the others without reading git's history, and
/// 0004 says the check needs no cooperation from git, so the caller names all
/// four.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The merge base `O`: the tree both sides started from.
    pub common: PathBuf,
    /// One parent of the merge, `A`.
    pub ours: PathBuf,
    /// The other parent, `B`.
    pub theirs: PathBuf,
    /// The merge's result `M`, or `None` when the hosting provider made none.
    pub merge: Option<PathBuf>,
}

/// One item of a tree: the ID the text gives it, its digest, and the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seeded {
    pub(crate) id: String,
    pub(crate) digest: String,
    pub(crate) item: Item,
    pub(crate) name: String,
}

/// One module of a tree, or of a state a composition produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Module {
    pub(crate) path: String,
    pub(crate) items: Vec<Seeded>,
}

/// A tree, read as its text alone says it ([identity.md] §1-§4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tree {
    pub(crate) name: String,
    pub(crate) modules: Vec<Module>,
    /// Why a tree did not read: a file that is not a tree, or a record that
    /// disagrees with the tree, as the path and the code.
    pub(crate) problems: Vec<(String, String)>,
}

impl Tree {
    /// The tree at `path`, with every ID read from its records.
    ///
    /// A record under `ids/` is the identity ([decision 0012]): an item no live
    /// record names is unregistered and gets its birth, and a record that
    /// disagrees with the tree is a problem the answer cannot get past.
    ///
    /// [decision 0012]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0012-a-record-is-the-identity.md
    fn read(path: &Path) -> io::Result<Self> {
        let package = Package::read(path)?;
        let mut problems: Vec<(String, String)> = package
            .problems()
            .iter()
            .map(|problem| (problem.file(), records::DISAGREES.to_owned()))
            .collect();

        let modules = package
            .modules()
            .iter()
            .map(|module| {
                problems.extend(module.problems.iter().map(|problem| {
                    (
                        problem.span.file_name().unwrap_or_default().to_owned(),
                        problem.code.to_owned(),
                    )
                }));
                Module {
                    path: module.path.clone(),
                    items: module
                        .items
                        .iter()
                        .map(|assigned| {
                            let item = &assigned.item;
                            Seeded {
                                id: assigned.id.clone(),
                                digest: assigned.digest.clone(),
                                item: item.clone(),
                                name: item.name().to_owned(),
                            }
                        })
                        .collect(),
                }
            })
            .collect();

        Ok(Self {
            name: package.name().to_owned(),
            modules,
            problems,
        })
    }

    /// The revision this tree has when named `name` ([identity.md] §6).
    fn revision(&self, name: &str) -> String {
        identity::revision(name, &modules_of(&self.modules))
    }

    /// How many items the tree holds.
    fn items(&self) -> usize {
        self.modules.iter().map(|module| module.items.len()).sum()
    }
}

/// The modules of a state in the shape a revision wants.
pub(crate) fn modules_of(state: &[Module]) -> Vec<(String, Vec<(String, String)>)> {
    state
        .iter()
        .map(|module| {
            (
                module.path.clone(),
                module
                    .items
                    .iter()
                    .map(|item| (item.id.clone(), item.digest.clone()))
                    .collect(),
            )
        })
        .collect()
}

/// The modules of a state in the shape a name table wants, with trees.
pub(crate) fn items_of(state: &[Module]) -> Vec<(String, Vec<(String, Item)>)> {
    state
        .iter()
        .map(|module| {
            (
                module.path.clone(),
                module
                    .items
                    .iter()
                    .map(|item| (item.id.clone(), item.item.clone()))
                    .collect(),
            )
        })
        .collect()
}

/// The span of an item: its whole printed form, from its first byte.
pub(crate) fn span(item: &Item) -> (usize, usize) {
    let mut text = String::new();
    printer::item_text(&mut text, item);
    (0, text.len())
}

/// Answers the question, or says what could not be decided.
pub fn check(request: &Request) -> Answer {
    let Some(merge) = &request.merge else {
        return Answer::no_merge_commit();
    };

    let mut incomplete: Vec<(String, String)> = Vec::new();
    let mut read = |path: &Path| match Tree::read(path) {
        Ok(tree) => Some(tree),
        Err(error) => {
            incomplete.push((shown(path), error.to_string()));
            None
        }
    };

    let read_common = read(&request.common);
    let read_ours = read(&request.ours);
    let read_theirs = read(&request.theirs);
    let read_merge = read(merge);
    let (Some(common), Some(ours), Some(theirs), Some(merged)) =
        (read_common, read_ours, read_theirs, read_merge)
    else {
        return Answer::could_not_decide(incomplete);
    };

    for tree in [&common, &ours, &theirs, &merged] {
        for (path, code) in &tree.problems {
            incomplete.push((path.clone(), code.clone()));
        }
    }
    if !incomplete.is_empty() {
        return Answer::could_not_decide(incomplete);
    }

    if common.items() + ours.items() + theirs.items() + merged.items() == 0 {
        return Answer::new(&common, &ours, &theirs, &merged).checked_nothing();
    }

    let mut findings = soundness::duplicate_ids(&common);
    findings.extend(soundness::duplicate_ids(&ours));
    findings.extend(soundness::duplicate_ids(&theirs));
    findings.extend(soundness::duplicate_ids(&merged));

    let mut produced = common.modules.clone();
    findings.extend(compose::apply(
        &mut produced,
        &diff::derive(&common.modules, &ours.modules),
    ));
    findings.extend(compose::apply(
        &mut produced,
        &diff::derive(&common.modules, &theirs.modules),
    ));
    findings.sort_by(|left, right| {
        (left.module.as_str(), left.item.as_str())
            .cmp(&(right.module.as_str(), right.item.as_str()))
    });
    findings.dedup_by(|left, right| left.code == right.code && left.item == right.item);

    let mut answer = Answer::new(&common, &ours, &theirs, &merged);
    if !findings.is_empty() {
        answer.status = ERRORS;
        answer.diagnostics = findings;
        return answer;
    }

    answer.diagnostics = soundness::unreferenced(&common.modules, &produced);
    answer.merged = Some(identity::revision(&common.name, &modules_of(&produced)));
    answer.differing = diff::differ(&produced, &merged.modules);
    if !answer.diagnostics.is_empty() || !answer.differing.is_empty() {
        answer.status = ERRORS;
    }
    answer
}

/// A path as an object shows it.
pub(crate) fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
