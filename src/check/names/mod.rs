//! Resolving a path to the item it names ([types.md] §10).
//!
//! A path is the same node in a type, an expression, and a pattern ([grammar.md]
//! §7), and §10 gives it one rule: a one-segment path names an item of the
//! referring module or one of `std`, and a longer path names the last segment of
//! the module the leading ones spell. Anything else is `WARP-E0102
//! unresolved-name`, and an item that resolves but is not `pub` from here is
//! `WARP-E0304 private-item`.
//!
//! What a name means has to be known before any type rule can use it — the calls
//! check already declines to read a path it cannot resolve ([`calls`]) — so this
//! is the first check that has to see more than one module at a time. [`Table`]
//! is that view: every module of every package a request named, what each
//! declares, and the twelve `std` primitives the toolchain owns.
//!
//! **This slice resolves; it does not type.** An answer is "an item of this
//! module", "an item of that module, and whether it is visible", or "nothing",
//! and nothing here says what the item's type is.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [`calls`]: super::calls

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::decode::Part;
use crate::diagnostic::{Diagnostic, Fix};
use crate::package::{Assigned, Package};
use crate::tree::Item;

use super::Found;

mod bindings;
mod walk;

#[cfg(test)]
mod tests;

/// `WARP-E0102 unresolved-name` ([diagnostics.md] §3).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(super) const UNRESOLVED: &str = "WARP-E0102";
/// The template `WARP-E0102` carries.
pub(super) const UNRESOLVED_TEMPLATE: &str = "unresolved-name";
/// `WARP-E0304 private-item` ([diagnostics.md] §3).
pub(super) const PRIVATE: &str = "WARP-E0304";
/// The template `WARP-E0304` carries.
pub(super) const PRIVATE_TEMPLATE: &str = "private-item";

/// The module `std` belongs to, which no package may declare ([files.md] §2).
///
/// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
pub(super) const STD: &[&str] = &["std"];

/// The names a type is written with that no item declares ([types.md] §1).
///
/// Six arrive as [`Ty::Prim`](crate::tree::Prim) and are never paths; `Unit`
/// arrives as a path because the pinned corpus spells it that way, which is
/// [warp#114](https://github.com/warp-lang/warp/issues/114) — the grammar does
/// not list it among the primitives that `types.md` does. Resolving it here is
/// what keeps `-> Unit` from reading as an unknown name until that is settled.
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
pub(super) const PRIMITIVES: &[&str] = &["Bool", "Int", "U32", "F64", "String", "Bytes", "Unit"];

/// The types and error cases `std` declares ([stdlib.md] §3, [types.md] §6).
///
/// `List` and `Map` are the two collections, declared by the toolchain rather
/// than by a package, and `IoError` and `NotUtf8` are the error cases its
/// primitives return. A program writes them unqualified, so they resolve from
/// every module the way `std`'s functions do.
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
pub(super) const STD_TYPES: &[&str] = &["List", "Map", "IoError", "NotUtf8"];

/// The twelve primitives `std` holds ([stdlib.md] §2).
///
/// [stdlib.md]: https://github.com/warp-lang/warp/blob/main/docs/stdlib.md
pub(super) const STD_PRIMITIVES: &[&str] = &[
    "panic",
    "assert",
    "read_file",
    "write_file",
    "stdout_write",
    "stderr_write",
    "bytes_of",
    "string_from_bytes",
    "slice_bytes",
    "slice_string",
    "push_bytes",
    "push_string",
];

/// One module's declarations: its items, and the variants its types carry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Decls {
    /// The items, by name, with the ID that names them and whether they are `pub`.
    pub(super) items: BTreeMap<String, Declared>,
    /// The variants its enum types declare, by name, visible as their type is.
    pub(super) variants: BTreeMap<String, bool>,
}

/// One declared item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Declared {
    /// Its ID, or `None` for a `std` primitive, which no package record names.
    pub(super) id: Option<String>,
    /// Whether it is visible outside its module.
    pub(super) public: bool,
    /// Its tree, which the `pub` fix is written against.
    pub(super) item: Option<Item>,
}

/// Every module the request can see, and what each declares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Table {
    modules: BTreeMap<Vec<String>, Decls>,
}

/// What a path names, from one module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Resolution {
    /// An item, with whether it is visible from the referring module.
    Item {
        /// The ID of the item, when a package declares it.
        id: Option<String>,
        /// Whether the item is `pub`, or in the referring module, or `std`'s.
        visible: bool,
    },
    /// Nothing declares that name.
    Unknown,
}

impl Table {
    /// Every module of every package a request named, plus `std`.
    pub(super) fn of(packages: &[Package]) -> Self {
        let mut modules: BTreeMap<Vec<String>, Decls> = BTreeMap::new();

        for package in packages {
            for module in package.modules() {
                let segments: Vec<String> = module.path.split("::").map(str::to_owned).collect();
                let decls = modules.entry(segments).or_default();

                for assigned in &module.items {
                    let public = is_public(&assigned.item);
                    decls.items.insert(
                        assigned.item.name().to_owned(),
                        Declared {
                            id: Some(assigned.id.clone()),
                            public,
                            item: Some(assigned.item.clone()),
                        },
                    );

                    if let Item::Type(item) = &assigned.item {
                        for variant in &item.variants {
                            decls.variants.insert(variant.name.clone(), public);
                        }
                    }
                }
            }
        }

        let std = modules
            .entry(STD.iter().map(|segment| (*segment).to_owned()).collect())
            .or_default();
        for primitive in PRIMITIVES {
            std.items.insert(
                (*primitive).to_owned(),
                Declared {
                    id: None,
                    public: true,
                    item: None,
                },
            );
        }
        for name in STD_TYPES {
            std.items.insert(
                (*name).to_owned(),
                Declared {
                    id: None,
                    public: true,
                    item: None,
                },
            );
        }
        for primitive in STD_PRIMITIVES {
            std.items.insert(
                (*primitive).to_owned(),
                Declared {
                    id: None,
                    public: true,
                    item: None,
                },
            );
        }

        Self { modules }
    }

    /// What `path` names when written in `module`.
    pub(super) fn resolve(&self, module: &[String], path: &[String]) -> Resolution {
        match path {
            [] => Resolution::Unknown,
            [name] => self
                .local(module, name)
                .or_else(|| self.in_std(name))
                .unwrap_or(Resolution::Unknown),
            _ => {
                let (named, name) = path.split_at(path.len() - 1);
                match self.modules.get(named) {
                    Some(decls) => match decls.items.get(&name[0]) {
                        Some(declared) => Resolution::Item {
                            id: declared.id.clone(),
                            visible: declared.public,
                        },
                        None => Resolution::Unknown,
                    },
                    None => Resolution::Unknown,
                }
            }
        }
    }

    /// What a pattern's name denotes: an item, or a case a type declares.
    pub(super) fn resolve_case(&self, module: &[String], path: &[String]) -> Resolution {
        let (named, name) = match path {
            [name] => (module, name.as_str()),
            _ => {
                let (named, name) = path.split_at(path.len() - 1);
                (named, name[0].as_str())
            }
        };

        let Some(decls) = self.modules.get(named) else {
            return Resolution::Unknown;
        };

        if let Some(declared) = decls.items.get(name) {
            return Resolution::Item {
                id: declared.id.clone(),
                visible: named == module || declared.public,
            };
        }

        match decls.variants.get(name) {
            Some(public) => Resolution::Item {
                id: None,
                visible: named == module || *public,
            },
            None => Resolution::Unknown,
        }
    }

    /// The item a path names, with its ID, when this package declares it.
    pub(super) fn target(&self, module: &[String], path: &[String]) -> Option<(&str, &Item)> {
        let (named, name) = match path {
            [name] => (module, name.as_str()),
            _ => {
                let (named, name) = path.split_at(path.len() - 1);
                (named, name[0].as_str())
            }
        };

        let declared = self.modules.get(named)?.items.get(name)?;
        let id = declared.id.as_deref()?;
        let item = declared.item.as_ref()?;
        Some((id, item))
    }

    fn local(&self, module: &[String], name: &str) -> Option<Resolution> {
        let declared = self.modules.get(module)?.items.get(name)?;
        Some(Resolution::Item {
            id: declared.id.clone(),
            visible: true,
        })
    }

    fn in_std(&self, name: &str) -> Option<Resolution> {
        let std = self.modules.get(
            STD.iter()
                .map(|segment| (*segment).to_owned())
                .collect::<Vec<_>>()
                .as_slice(),
        )?;
        let declared = std.items.get(name)?;
        Some(Resolution::Item {
            id: declared.id.clone(),
            visible: declared.public,
        })
    }
}

/// Whether an item is visible outside its module ([types.md] §10).
fn is_public(item: &Item) -> bool {
    match item {
        Item::Fn(item) => item.public,
        Item::Type(item) => item.public,
        Item::Error(item) => item.public,
        Item::Const(item) => item.public,
        Item::Primitive(item) => item.public,
        Item::Instruction(_) | Item::Skill(_) => false,
    }
}

/// Every diagnostic `assigned` has for the names it writes.
pub(super) fn check(table: &Table, module: &str, assigned: &Assigned) -> Vec<Found> {
    let segments: Vec<String> = module.split("::").map(str::to_owned).collect();
    walk::item(table, &segments, assigned)
        .into_iter()
        .map(Found::File)
        .collect()
}

/// `WARP-E0102` at the node `path` names.
pub(super) fn unresolved(id: &str, range: std::ops::Range<usize>, path: &[String]) -> Diagnostic {
    Diagnostic::item_with_params(
        UNRESOLVED,
        UNRESOLVED_TEMPLATE,
        id,
        range.start,
        range.end,
        vec![("path", path.join("::"))],
    )
}

/// `WARP-E0304` at the node `path` names, with the `pub` fix when the item is in
/// this package.
pub(super) fn private(
    id: &str,
    range: std::ops::Range<usize>,
    path: &[String],
    target: Option<(&str, &Item)>,
) -> Diagnostic {
    let diagnostic = Diagnostic::item_with_params(
        PRIVATE,
        PRIVATE_TEMPLATE,
        id,
        range.start,
        range.end,
        vec![("path", path.join("::"))],
    );

    match target.and_then(|(item_id, item)| publish(item_id, item)) {
        Some(fix) => diagnostic.with_fix(fix),
        None => diagnostic,
    }
}

/// The fix that makes `item` `pub`, written as a signature edit.
fn publish(item_id: &str, item: &Item) -> Option<Fix> {
    let node = signature(item)?;
    Fix::new("Mark the item `pub`")
        .replace(item_id, item, Part::Signature, node)
        .ok()
}

/// The signature node of `item` with `public` set, in §7's key order.
fn signature(item: &Item) -> Option<Value> {
    let full: Value = serde_json::from_str(&crate::canonical::item(item)).ok()?;
    let object = full.as_object()?;

    let keys: &[&str] = match item {
        Item::Fn(_) => &[
            "public",
            "name",
            "type_params",
            "params",
            "returns",
            "effects",
            "requires",
            "ensures",
        ],
        Item::Primitive(_) => &[
            "public",
            "name",
            "type_params",
            "params",
            "returns",
            "effects",
        ],
        Item::Const(_) => &["public", "name", "ty"],
        Item::Type(_) => &["public", "name", "type_params"],
        Item::Error(_) => &["public", "name"],
        Item::Instruction(_) | Item::Skill(_) => return None,
    };

    let mut signature = Map::new();
    for key in keys {
        let value = if *key == "public" {
            json!(true)
        } else {
            object.get(*key)?.clone()
        };
        signature.insert((*key).to_owned(), value);
    }

    Some(Value::Object(signature))
}
