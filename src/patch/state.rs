//! The tree a patch works on: every module with a tree, its items, its IDs.
//!
//! A revision is a function of this and nothing else ([identity.md] §6), so a
//! patch that changes nothing here changes no revision.
//!
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use crate::identity;
use crate::package::Package;
use crate::tree::Item;

/// The tree a request works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct State {
    pub(super) name: String,
    pub(super) modules: Vec<ModuleState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModuleState {
    pub(super) path: String,
    pub(super) file: String,
    pub(super) items: Vec<Item>,
    pub(super) ids: Vec<String>,
}

impl State {
    pub(super) fn of(package: &Package) -> Self {
        let modules = package
            .modules()
            .iter()
            .filter_map(|module| {
                let tree = module.tree.as_ref()?;
                Some(ModuleState {
                    path: module.path.clone(),
                    file: module.file.clone(),
                    items: tree.items.clone(),
                    ids: module.items.iter().map(|item| item.id.clone()).collect(),
                })
            })
            .collect();

        Self {
            name: package.name().to_owned(),
            modules,
        }
    }

    pub(super) fn revision(&self) -> String {
        let modules: Vec<(String, Vec<(String, String)>)> = self
            .modules
            .iter()
            .map(|module| {
                let items = module
                    .items
                    .iter()
                    .zip(&module.ids)
                    .map(|(item, id)| (id.clone(), identity::item_digest(item)))
                    .collect();
                (module.path.clone(), items)
            })
            .collect();

        identity::revision(&self.name, &modules)
    }

    /// The module and item an ID names.
    pub(super) fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.modules.iter().enumerate().find_map(|(at, module)| {
            module
                .ids
                .iter()
                .position(|known| known == id)
                .map(|index| (at, index))
        })
    }

    /// The module whose path is `path`.
    pub(super) fn module(&self, path: &str) -> Option<usize> {
        self.modules.iter().position(|module| module.path == path)
    }
}
