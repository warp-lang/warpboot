//! The committed records: which item each ID is ([identity.md] §3, §4).
//!
//! An item's ID is not derived from its text, and not derived from its record
//! either: it is *the name of the record file* the tree was committed with. The
//! record says which item that file names, by the item's kind, its current module,
//! and its current name. Reading therefore never computes an ID for an item a live
//! record names, and a live record that names no item of its own — or names one
//! another live record names too — is `WARP-E0508`, reported and never reconciled:
//! the toolchain cannot know whether the tree or the record is right, and the two
//! repairs are opposite ones ([decision 0012]).
//!
//! Deriving an ID is what a *birth* does: an item no record names is unregistered,
//! and the ID it would be registered with is the birth preimage of §2 with the
//! smallest ordinal no record claims.
//!
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [decision 0012]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0012-a-record-is-the-identity.md

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::identity::{self, Kind};
use crate::tree::Item;

mod disagreement;

pub use disagreement::Disagreement;

/// The directory a package keeps its record files in ([identity.md] §3).
pub const RECORDS: &str = "ids";

/// The code a live record that does not name exactly one item carries ([diagnostics.md] §3).
pub const DISAGREES: &str = "WARP-E0508";

/// The template that code carries.
pub const DISAGREES_TEMPLATE: &str = "record-disagrees-with-tree";

/// The alphabet an ID's body is written in ([identity.md] §2).
const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz234567";

/// One item's record file ([identity.md] §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The item's kind.
    pub kind: Kind,
    /// The module the item was born in.
    pub birth_module: String,
    /// The name the item was born with.
    pub birth_name: String,
    /// Which item of that kind, birth module, and birth name this is.
    pub ordinal: u32,
    /// The module the item is in now.
    pub module: String,
    /// The name the item has now.
    pub name: String,
    /// Whether the item has been deleted.
    pub retired: bool,
}

impl Record {
    /// The record as its canonical line ([identity.md] §3).
    pub fn to_json(&self) -> String {
        format!(
            "{{\"kind\":\"{}\",\"birth_module\":{},\"birth_name\":{},\"ordinal\":{},\"module\":{},\"name\":{},\"retired\":{}}}",
            self.kind.name(),
            quoted(&self.birth_module),
            quoted(&self.birth_name),
            self.ordinal,
            quoted(&self.module),
            quoted(&self.name),
            self.retired
        )
    }

    /// A record read back from its line.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text.trim()).map_err(|error| error.to_string())?;
        let field = |name: &str| {
            value
                .get(name)
                .ok_or_else(|| format!("a record has no `{name}`"))
        };

        Ok(Record {
            kind: field("kind").and_then(|value| {
                value
                    .as_str()
                    .and_then(Kind::named)
                    .ok_or_else(|| "a record's `kind` is not one".to_owned())
            })?,
            birth_module: field("birth_module")?
                .as_str()
                .ok_or("a record's `birth_module` is not a string")?
                .to_owned(),
            birth_name: field("birth_name")?
                .as_str()
                .ok_or("a record's `birth_name` is not a string")?
                .to_owned(),
            ordinal: field("ordinal")?
                .as_u64()
                .ok_or("a record's `ordinal` is not a number")? as u32,
            module: field("module")?
                .as_str()
                .ok_or("a record's `module` is not a string")?
                .to_owned(),
            name: field("name")?
                .as_str()
                .ok_or("a record's `name` is not a string")?
                .to_owned(),
            retired: field("retired")?
                .as_bool()
                .ok_or("a record's `retired` is not a boolean")?,
        })
    }
}

/// The file an ID's record lives in: its 26-letter body and `.id` ([identity.md] §3).
pub fn file_name(id: &str) -> String {
    let body = id.strip_prefix("w1:").unwrap_or(id);
    format!("{body}.id")
}

/// The path a diagnostic about `id`'s record names.
pub fn shown_path(id: &str) -> String {
    format!("{RECORDS}/{}", file_name(id))
}

/// The ID a record file's name gives, or `None` when the name is not one.
fn id_of(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let shaped = stem.len() == 26 && stem.chars().all(|letter| ALPHABET.contains(letter));
    shaped.then(|| format!("w1:{stem}"))
}

/// One item's ID, the record that names it, and whether that record exists yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    /// The ID: the record file's name, or the birth this item would be registered
    /// with.
    pub id: String,
    /// Whether the package's `ids/` already names the item.
    pub registered: bool,
    /// The record that gives the item its ID: the one on disk, or the one
    /// registration would write ([identity.md] §4).
    pub record: Record,
}

/// One item the tree holds, as the disagreement check reads it.
#[derive(Debug, Clone, Copy)]
pub struct Held<'a> {
    /// The module the item is in.
    pub module: &'a str,
    /// Its kind.
    pub kind: Kind,
    /// Its name now.
    pub name: &'a str,
    /// The ID reading gave it: a record's, or the birth it would be registered with.
    pub id: &'a str,
}

/// Every record a package holds, by the ID its file names ([identity.md] §3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    /// The records, by ID, in file-name order.
    pub records: Vec<(String, Record)>,
}

impl Registry {
    /// The registry a package has, or an empty one when it has no `ids/`.
    ///
    /// A file in `ids/` whose name is not an ID, or whose body is not a record, is
    /// not a record this compiler can read: it is refused rather than skipped,
    /// because a record it cannot read is not a record it may treat as absent.
    pub fn read(package: &Path) -> io::Result<Self> {
        let dir = package.join(RECORDS);
        if !dir.is_dir() {
            return Ok(Self::default());
        }

        let mut paths: Vec<PathBuf> = fs::read_dir(&dir)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "id"))
            .collect();
        paths.sort();

        let mut records = Vec::new();
        for path in paths {
            let id = id_of(&path).ok_or_else(|| {
                io::Error::other(format!(
                    "{}: a record's name is 26 base32 letters and `.id`",
                    path.display()
                ))
            })?;
            let text = fs::read_to_string(&path)?;
            let record = Record::from_json(&text)
                .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))?;
            records.push((id, record));
        }

        Ok(Self { records })
    }

    /// The ID every item of one file has, and whether a record already names it.
    ///
    /// Reading never writes ([identity.md] §4): an item with no live record gets
    /// the ID it would be registered with, and says that it is unregistered.
    pub fn assign(&self, module: &str, items: &[Item]) -> Vec<Assignment> {
        let mut assigned = Vec::new();
        let mut claimed: Vec<(Kind, String, String, u32)> = Vec::new();

        for item in items {
            let kind = Kind::of(item);
            let name = item.name();

            let live = self.records.iter().find(|(_, record)| {
                record.kind == kind
                    && record.module == module
                    && record.name == name
                    && !record.retired
            });

            let (id, record, registered) = match live {
                Some((id, record)) => (id.clone(), record.clone(), true),
                None => {
                    let ordinal = self.free_ordinal(kind, module, name, &claimed);
                    claimed.push((kind, module.to_owned(), name.to_owned(), ordinal));
                    let record = Record {
                        kind,
                        birth_module: module.to_owned(),
                        birth_name: name.to_owned(),
                        ordinal,
                        module: module.to_owned(),
                        name: name.to_owned(),
                        retired: false,
                    };
                    (identity::id(kind, module, name, ordinal), record, false)
                }
            };

            assigned.push(Assignment {
                id,
                registered,
                record,
            });
        }

        assigned
    }

    /// Writes a record, which is what registration does on an accepted patch.
    pub fn write(package: &Path, id: &str, record: &Record) -> io::Result<()> {
        let dir = package.join(RECORDS);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join(file_name(id)), format!("{}\n", record.to_json()))
    }

    /// Every live record that does not name exactly one item ([identity.md] §4).
    ///
    /// A record matches by its kind, module, and name, and it has to match one
    /// item and be the only live record that does. Two live records that name one
    /// item are the same disagreement seen from each of them, and each produces
    /// its own diagnostic. The tree carries every item at the triple, so a text
    /// merge that left two of one kind and name loses neither.
    pub fn disagreements(&self, held: &[Held<'_>]) -> Vec<Disagreement> {
        let live: Vec<&(String, Record)> = self
            .records
            .iter()
            .filter(|(_, record)| !record.retired)
            .collect();

        let mut found = Vec::new();
        for (id, record) in &live {
            let names: Vec<&Held<'_>> = held
                .iter()
                .filter(|item| {
                    item.kind == record.kind
                        && item.module == record.module
                        && item.name == record.name
                })
                .collect();
            let shared = live.iter().any(|(other, other_record)| {
                other != id
                    && other_record.kind == record.kind
                    && other_record.module == record.module
                    && other_record.name == record.name
            });

            if names.len() == 1 && !shared {
                continue;
            }

            found.push(Disagreement {
                id: (*id).clone(),
                record: (*record).clone(),
                tree: names
                    .iter()
                    .map(|item| (item.id.to_owned(), item.kind))
                    .collect(),
            });
        }
        found
    }

    /// The smallest ordinal no record and no earlier birth claims.
    fn free_ordinal(
        &self,
        kind: Kind,
        birth_module: &str,
        birth_name: &str,
        claimed: &[(Kind, String, String, u32)],
    ) -> u32 {
        let mut ordinal = 0;
        loop {
            let taken = self.records.iter().any(|(_, record)| {
                record.kind == kind
                    && record.birth_module == birth_module
                    && record.birth_name == birth_name
                    && record.ordinal == ordinal
            }) || claimed.iter().any(
                |(claimed_kind, claimed_module, claimed_name, claimed_ordinal)| {
                    *claimed_kind == kind
                        && claimed_module == birth_module
                        && claimed_name == birth_name
                        && *claimed_ordinal == ordinal
                },
            );

            if !taken {
                return ordinal;
            }
            ordinal += 1;
        }
    }
}
/// A string as a JSON string with `"` and `\` escaped and controls as `\u00XX`.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            character if character <= '\u{1f}' => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    fn file(source: &str) -> crate::tree::File {
        let (tree, diagnostics) = parser::parse_text("a.warp", source);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        tree
    }

    fn record(kind: Kind, module: &str, birth: &str, ordinal: u32, name: &str) -> Record {
        Record {
            kind,
            birth_module: module.to_owned(),
            birth_name: birth.to_owned(),
            ordinal,
            module: module.to_owned(),
            name: name.to_owned(),
            retired: false,
        }
    }

    fn held<'a>(module: &'a str, kind: Kind, name: &'a str, id: &'a str) -> Held<'a> {
        Held {
            module,
            kind,
            name,
            id,
        }
    }

    #[test]
    fn a_record_reads_back_as_it_was_written() {
        let record = record(Kind::Type, "a::b", "Header", 2, "Header");
        assert_eq!(Record::from_json(&record.to_json()), Ok(record));
    }

    #[test]
    fn a_record_file_is_named_by_the_id_it_holds() {
        let id = identity::id(Kind::Function, "a", "parse", 0);

        assert_eq!(file_name(&id), format!("{}.id", &id[3..]));
        assert_eq!(shown_path(&id), format!("ids/{}.id", &id[3..]));
        assert_eq!(id_of(Path::new(&shown_path(&id))), Some(id));
    }

    #[test]
    fn a_name_that_is_not_an_id_is_not_a_record() {
        assert_eq!(id_of(Path::new("ids/short.id")), None);
        assert_eq!(id_of(Path::new("ids/KB4M2NQ7V3X0T8Z5R1Y6P9CWSQ.id")), None);
    }

    #[test]
    fn a_record_follows_an_item_through_a_rename() {
        let record = record(Kind::Function, "a", "parse_header", 0, "parse");
        let id = identity::id(Kind::Function, "a", "parse_header", 0);
        let registry = Registry {
            records: vec![(id.clone(), record.clone())],
        };

        let renamed = file("module a\n\nfn parse(bytes: &Bytes) -> Int {\n    1\n}\n");
        let assigned = registry.assign("a", &renamed.items);
        assert_eq!(assigned[0].id, id);
        assert!(assigned[0].registered);

        // The birth `parse_header` is taken, so text that reintroduces it is a
        // different item: an ID is never reused for a new one (contract §2).
        let born = file("module a\n\nfn parse_header() -> Int {\n    0\n}\n");
        assert_ne!(registry.assign("a", &born.items)[0].id, id);
    }

    #[test]
    fn an_item_no_record_names_is_unregistered_and_gets_its_birth() {
        let registry = Registry::default();
        let tree = file("module a\n\nfn f() -> Int {\n    0\n}\n");

        let assigned = registry.assign("a", &tree.items);
        assert_eq!(assigned[0].id, identity::id(Kind::Function, "a", "f", 0));
        assert!(!assigned[0].registered);
        assert_eq!(assigned[0].record.birth_name, "f");
    }

    #[test]
    fn two_items_of_one_name_in_one_module_differ_by_ordinal() {
        let registry = Registry::default();
        let tree = file("module a\n\nfn f() -> Int {\n    0\n}\n\nfn f() -> Int {\n    1\n}\n");

        let assigned = registry.assign("a", &tree.items);
        assert_ne!(assigned[0].id, assigned[1].id);
        assert!(!assigned[0].registered);
    }

    #[test]
    fn a_live_record_that_names_no_item_disagrees() {
        let id = identity::id(Kind::Function, "a", "gone", 0);
        let registry = Registry {
            records: vec![(id.clone(), record(Kind::Function, "a", "gone", 0, "gone"))],
        };
        let one = identity::id(Kind::Function, "a", "one", 0);

        let found = registry.disagreements(&[held("a", Kind::Function, "one", &one)]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, id);
        assert!(found[0].tree.is_empty());
    }

    #[test]
    fn two_live_records_naming_one_item_each_disagree() {
        let one = identity::id(Kind::Function, "a", "f", 0);
        let other = identity::id(Kind::Function, "a", "g", 0);
        let registry = Registry {
            records: vec![
                (one.clone(), record(Kind::Function, "a", "f", 0, "f")),
                (other.clone(), record(Kind::Function, "a", "g", 0, "f")),
            ],
        };

        let found = registry.disagreements(&[held("a", Kind::Function, "f", &one)]);
        assert_eq!(found.len(), 2, "{found:?}");
        for disagreement in &found {
            assert_eq!(
                disagreement.tree,
                vec![(one.clone(), Kind::Function)],
                "each record sees the item the other names"
            );
        }
    }

    #[test]
    fn a_retired_record_names_nothing_and_is_not_checked() {
        let gone = identity::id(Kind::Function, "a", "gone", 0);
        let mut retired = record(Kind::Function, "a", "gone", 0, "gone");
        retired.retired = true;
        let registry = Registry {
            records: vec![(gone, retired)],
        };

        assert!(registry.disagreements(&[]).is_empty());
    }
}
