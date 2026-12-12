//! The state a patch is applied to: the package, and what it now says.
//!
//! Reading is [`Package::read`]'s answer, which already assigns every item its ID
//! and digest, plus the record that gave it one. Writing is the modules an edit
//! changed and the records it rewrote; a module is printed once and read back
//! before anything is written, so what lands is what the next read sees.

use std::io;
use std::path::Path;

use crate::identity;
use crate::package::Package;
use crate::parser;
use crate::printer;
use crate::records::{Record, Registry};
use crate::tree::{File, Item};

use super::{EXPECTATION_MISMATCH, Edit, MALFORMED_SUBTREE, Rejection, UNKNOWN_ITEM};

/// One module of the state a patch is applied to.
#[derive(Clone)]
pub(crate) struct ModuleState {
    pub(crate) path: String,
    pub(crate) file: String,
    pub(crate) items: Vec<ItemState>,
    pub(crate) changed: bool,
}

/// One item of that state.
#[derive(Clone)]
pub(crate) struct ItemState {
    pub(crate) id: String,
    pub(crate) item: Item,
    pub(crate) digest: String,
    pub(crate) record: Record,
    pub(crate) rewritten: bool,
}

/// The package a patch is applied to, and what it now says.
#[derive(Clone)]
pub(crate) struct State {
    pub(crate) name: String,
    pub(crate) modules: Vec<ModuleState>,
    /// The records a `delete` retired, with their IDs and the edit that retired them.
    pub(crate) retired: Vec<(usize, String, Record)>,
}

impl State {
    /// The package at `root`, as it is before the patch.
    ///
    /// A package whose records disagree with its tree holds no items, and a patch
    /// is not applied to a tree the toolchain could not read ([identity.md] §4):
    /// what a patch returns for such a package is undecided (warp#157).
    pub(crate) fn read(root: &Path) -> io::Result<Self> {
        let package = Package::read(root)?;
        if let Some(problem) = package.problems().first() {
            return Err(io::Error::other(format!(
                "{}; a patch against a package whose records disagree is undecided (warp#157)",
                problem.to_line()
            )));
        }
        Ok(Self {
            name: package.name().to_owned(),
            retired: Vec::new(),
            modules: package
                .modules()
                .iter()
                .map(|module| ModuleState {
                    path: module.path.clone(),
                    file: module.file.clone(),
                    changed: false,
                    items: module
                        .items
                        .iter()
                        .map(|assigned| ItemState {
                            id: assigned.id.clone(),
                            item: assigned.item.clone(),
                            digest: assigned.digest.clone(),
                            record: assigned.record.clone(),
                            rewritten: false,
                        })
                        .collect(),
                })
                .collect(),
        })
    }

    /// Applies one edit, or says why it cannot be.
    pub(crate) fn edit(
        &mut self,
        index: usize,
        edit: &Edit,
        original: &State,
    ) -> Result<Option<String>, Rejection> {
        let (id, expect) = match edit {
            Edit::Replace { item, expect, .. }
            | Edit::Append { item, expect, .. }
            | Edit::Rename { item, expect, .. }
            | Edit::Delete { item, expect } => (item, expect),
        };
        let (module, at) = self.find(id).ok_or_else(|| Rejection {
            edit: index,
            code: UNKNOWN_ITEM,
            template: "unknown-item",
            item: Some(id.clone()),
            current: original.current(id),
            related: Vec::new(),
        })?;

        if let Some(expect) = expect {
            let found = original.digest(id);
            if found.as_deref() != Some(expect.as_str()) {
                return Err(Rejection {
                    edit: index,
                    code: EXPECTATION_MISMATCH,
                    template: "expectation-mismatch",
                    item: Some(id.clone()),
                    current: original.current(id),
                    related: Vec::new(),
                });
            }
        }

        match edit {
            Edit::Replace { part, with, .. } => self.replace_part(index, module, at, *part, with),
            Edit::Append { with, .. } => self.append(index, module, at, with),
            Edit::Rename { name, .. } => self.rename(index, module, at, name),
            Edit::Delete { .. } => self.delete(index, module, at),
        }
    }

    /// The module and position an ID names.
    pub(crate) fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.modules.iter().enumerate().find_map(|(module, state)| {
            state
                .items
                .iter()
                .position(|item| item.id == id)
                .map(|at| (module, at))
        })
    }

    /// The item an ID names, as its canonical node.
    pub(crate) fn current(&self, id: &str) -> Option<String> {
        self.find(id)
            .map(|(module, at)| crate::canonical::item(&self.modules[module].items[at].item))
    }

    /// The ID and the tree of one item.
    pub(crate) fn item_at(&self, module: usize, at: usize) -> (String, Item) {
        let entry = &self.modules[module].items[at];
        (entry.id.clone(), entry.item.clone())
    }

    /// The digest the item has in this state.
    pub(crate) fn digest(&self, id: &str) -> Option<String> {
        self.find(id)
            .map(|(module, at)| self.modules[module].items[at].digest.clone())
    }

    /// Every module and its items, in the shape a name resolves against.
    pub(crate) fn modules_of(&self) -> Vec<(String, Vec<(String, Item)>)> {
        self.modules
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

    /// Replaces an item's tree, and says the digest it produced.
    pub(crate) fn put(&mut self, module: usize, at: usize, item: Item) -> String {
        let digest = identity::item_digest(&item);
        let entry = &mut self.modules[module].items[at];
        entry.item = item;
        entry.digest = digest.clone();
        entry.rewritten = true;
        self.modules[module].changed = true;
        digest
    }

    /// The revision of the state as it now is ([identity.md] §6).
    pub(crate) fn revision(&self) -> String {
        let modules: Vec<(String, Vec<(String, String)>)> = self
            .modules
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
            .collect();
        identity::revision(&self.name, &modules)
    }

    /// Writes the modules an edit changed and the records it rewrote.
    pub(crate) fn write(&self, root: &Path) -> io::Result<()> {
        for module in &self.modules {
            if !module.changed {
                continue;
            }

            let file = File {
                module: module.path.split("::").map(str::to_owned).collect(),
                items: module.items.iter().map(|item| item.item.clone()).collect(),
            };
            let text = printer::print(&file);

            let (reparsed, diagnostics) = parser::parse_text(&module.file, &text);
            if !diagnostics.is_empty() || reparsed.items.len() != module.items.len() {
                let why = diagnostics.first().map_or_else(
                    || "a different item count".to_owned(),
                    |d| d.code.to_owned(),
                );
                return Err(io::Error::other(format!(
                    "{} printed text does not read back: {why}",
                    module.file
                )));
            }

            std::fs::write(root.join(&module.file), text)?;
        }

        for module in &self.modules {
            for item in &module.items {
                if item.rewritten {
                    Registry::write(root, &item.id, &item.record)?;
                }
            }
        }
        for (_, id, record) in &self.retired {
            Registry::write(root, id, record)?;
        }
        Ok(())
    }
}

/// The template a `5xxx` code carries ([diagnostics.md] §3).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(crate) fn template_of(code: &str) -> &'static str {
    match code {
        super::UNKNOWN_ITEM => "unknown-item",
        super::EXPECTATION_MISMATCH => "expectation-mismatch",
        super::NOT_REPLACEABLE => "not-replaceable",
        super::MALFORMED_SUBTREE => "malformed-subtree",
        super::NAME_IN_USE => "name-in-use",
        super::ITEM_STILL_REFERENCED => "item-still-referenced",
        _ => MALFORMED_SUBTREE,
    }
}
