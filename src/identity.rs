//! Item identity, digests, and revisions ([identity.md]).
//!
//! An item's ID depends only on the identity it was born with — its kind, its
//! module, its name, and an ordinal — so a rename, a move, or any change to its
//! body leaves it alone. Everything else is a digest over the canonical bytes of
//! [grammar.md] §7, which is why [canonical](crate::canonical) and this module
//! are the two halves of one promise: two implementations that agree on a tree
//! agree on every ID, digest, and revision in it.
//!
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::canonical;
use crate::tree::{File, Item};

/// The directory a package keeps its record files in ([identity.md] §3).
pub const RECORDS: &str = "ids";

/// What the preimage's first line is ([identity.md] §2).
const ITEM_DOMAIN: &str = "warp-item-1";

/// What a revision's preimage's first line is ([identity.md] §6).
const REVISION_DOMAIN: &str = "warp-revision-1";

/// The kind of an item, as identity names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A function with a body.
    Function,
    /// A struct or an enum.
    Type,
    /// An error case.
    Error,
    /// A constant.
    Constant,
    /// An instruction.
    Instruction,
    /// A skill.
    Skill,
}

impl Kind {
    /// The name the preimage and the record use.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Function => "function",
            Kind::Type => "type",
            Kind::Error => "error",
            Kind::Constant => "constant",
            Kind::Instruction => "instruction",
            Kind::Skill => "skill",
        }
    }

    /// The kind of an item.
    pub fn of(item: &Item) -> Self {
        match item {
            Item::Fn(_) | Item::Primitive(_) => Kind::Function,
            Item::Type(_) => Kind::Type,
            Item::Error(_) => Kind::Error,
            Item::Const(_) => Kind::Constant,
            Item::Instruction(_) => Kind::Instruction,
            Item::Skill(_) => Kind::Skill,
        }
    }

    /// The kind `name` names, if it names one.
    pub fn named(name: &str) -> Option<Self> {
        [
            Kind::Function,
            Kind::Type,
            Kind::Error,
            Kind::Constant,
            Kind::Instruction,
            Kind::Skill,
        ]
        .into_iter()
        .find(|kind| kind.name() == name)
    }
}

/// One item's record file ([identity.md] §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The item's kind.
    pub kind: Kind,
    /// The module the item is in now.
    pub module: String,
    /// The name the item was born with.
    pub birth: String,
    /// Which item of that kind and name this is.
    pub ordinal: u32,
    /// The name the item has now.
    pub name: String,
    /// Whether the item has been deleted.
    pub retired: bool,
}

impl Record {
    /// The item's ID, which depends only on what it was born with.
    pub fn id(&self) -> String {
        id(self.kind, &self.module, &self.birth, self.ordinal)
    }

    /// The record as its canonical line ([identity.md] §3).
    pub fn to_json(&self) -> String {
        format!(
            "{{\"kind\":\"{}\",\"module\":{},\"birth\":{},\"ordinal\":{},\"name\":{},\"retired\":{}}}",
            self.kind.name(),
            quoted(&self.module),
            quoted(&self.birth),
            self.ordinal,
            quoted(&self.name),
            self.retired
        )
    }

    /// A record read back from its canonical line.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value: serde_json::Value =
            serde_json::from_str(text.trim()).map_err(|error| error.to_string())?;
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
            module: field("module")?
                .as_str()
                .ok_or("a record's `module` is not a string")?
                .to_owned(),
            birth: field("birth")?
                .as_str()
                .ok_or("a record's `birth` is not a string")?
                .to_owned(),
            ordinal: field("ordinal")?
                .as_u64()
                .ok_or("a record's `ordinal` is not a number")? as u32,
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

/// The ID a birth derives ([identity.md] §2).
pub fn id(kind: Kind, module: &str, birth: &str, ordinal: u32) -> String {
    let preimage = format!(
        "{ITEM_DOMAIN}\n{}\n{module}\n{birth}\n{ordinal}",
        kind.name()
    );
    format!("w1:{}", base32_130(&Sha256::digest(preimage.as_bytes())))
}

/// The first 130 bits of `digest`, in lowercase RFC 4648 base32 without padding.
pub fn base32_130(digest: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::with_capacity(26);

    for index in 0..130 {
        let byte = digest[index / 8];
        let bit = (byte >> (7 - index % 8)) & 1;
        if index % 5 == 0 {
            out.push(ALPHABET[usize::from(bit)] as char);
        } else {
            let last = out.pop().expect("a group has started");
            let index = ALPHABET
                .iter()
                .position(|candidate| *candidate as char == last)
                .expect("the alphabet holds its own letters");
            let value = index * 2 + usize::from(bit);
            out.push(ALPHABET[value] as char);
        }
    }

    out
}

/// An item's digest: `sha256:` and the hex of its canonical bytes ([identity.md] §5).
pub fn item_digest(item: &Item) -> String {
    digest_of(canonical::item(item).as_bytes())
}

/// The revision of a whole state ([identity.md] §6).
///
/// `modules` is the module path and its items as `(id, item digest)` pairs; the
/// order they arrive in does not matter, because the revision sorts both.
pub fn revision(package: &str, modules: &[(String, Vec<(String, String)>)]) -> String {
    let mut sorted: Vec<&(String, Vec<(String, String)>)> = modules.iter().collect();
    sorted.sort_by(|left, right| left.0.cmp(&right.0));

    let mut preimage = format!("{REVISION_DOMAIN}\n{package}\n");
    for (module, items) in sorted {
        preimage.push_str(module);
        preimage.push('\n');

        let mut items = items.clone();
        items.sort_by(|left, right| left.0.cmp(&right.0));
        for (id, digest) in items {
            preimage.push_str(&format!("{id} {digest}\n"));
        }
    }

    digest_of(preimage.as_bytes())
}

/// `sha256:` and the hex of `bytes`.
fn digest_of(bytes: &[u8]) -> String {
    let mut hex = String::from("sha256:");
    for byte in Sha256::digest(bytes) {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// One item's ID, and whether the record that gave it exists yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    /// The ID.
    pub id: String,
    /// Whether the tree's records already name it.
    pub registered: bool,
}

/// Every record a package holds ([identity.md] §3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    /// The records, by ID.
    pub records: Vec<(String, Record)>,
}

impl Registry {
    /// The registry a package has, or an empty one when it has no `ids/`.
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
            let text = fs::read_to_string(&path)?;
            let record = Record::from_json(&text)
                .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))?;
            records.push((record.id(), record));
        }

        Ok(Self { records })
    }

    /// The ID every item of one file has, and whether it was already registered.
    ///
    /// Reading never writes ([identity.md] §4): an item with no record gets the
    /// ID it would be registered with, and says that it is unregistered.
    pub fn assign(&self, module: &str, items: &[Item]) -> Vec<Assignment> {
        self.records(module, items)
            .into_iter()
            .map(|record| {
                let id = record.id();
                let registered = self.records.iter().any(|(known, _)| *known == id);
                Assignment { id, registered }
            })
            .collect()
    }

    /// The record each item of a module should have ([identity.md] §3).
    ///
    /// A record that already names the item is returned with its `name` and
    /// `module` brought up to date, which is what a rename and a move are; an
    /// item with no record gets the one it is born with. Registering the result
    /// is idempotent: two machines registering the same tree write identical
    /// bytes.
    pub fn records(&self, module: &str, items: &[Item]) -> Vec<Record> {
        let mut records = Vec::new();
        let mut claimed: Vec<(Kind, String, String, u32)> = Vec::new();

        for item in items {
            let kind = Kind::of(item);
            let name = item.name();

            let existing = self
                .records
                .iter()
                .find(|(_, record)| {
                    record.kind == kind
                        && record.module == module
                        && record.name == name
                        && !record.retired
                })
                .map(|(_, record)| record.clone());

            let record = match existing {
                Some(mut record) => {
                    record.name = name.to_owned();
                    record.module = module.to_owned();
                    record
                }
                None => {
                    let ordinal = self.free_ordinal(kind, module, name, &claimed);
                    claimed.push((kind, module.to_owned(), name.to_owned(), ordinal));
                    Record {
                        kind,
                        module: module.to_owned(),
                        birth: name.to_owned(),
                        ordinal,
                        name: name.to_owned(),
                        retired: false,
                    }
                }
            };

            records.push(record);
        }

        records
    }

    /// The smallest ordinal no record and no earlier birth claims.
    fn free_ordinal(
        &self,
        kind: Kind,
        module: &str,
        name: &str,
        claimed: &[(Kind, String, String, u32)],
    ) -> u32 {
        let mut ordinal = 0;
        loop {
            let taken = self.records.iter().any(|(_, record)| {
                record.kind == kind
                    && record.module == module
                    && record.birth == name
                    && record.ordinal == ordinal
            }) || claimed.iter().any(
                |(claimed_kind, claimed_module, claimed_name, claimed_ordinal)| {
                    *claimed_kind == kind
                        && claimed_module == module
                        && claimed_name == name
                        && *claimed_ordinal == ordinal
                },
            );

            if !taken {
                return ordinal;
            }
            ordinal += 1;
        }
    }

    /// Writes a record, which is what registration does on an accepted patch.
    pub fn write(&self, package: &Path, record: &Record) -> io::Result<()> {
        let dir = package.join(RECORDS);
        fs::create_dir_all(&dir)?;
        let id = record.id();
        let name = id.strip_prefix("w1:").unwrap_or(&id);
        fs::write(
            dir.join(format!("{name}.id")),
            format!("{}\n", record.to_json()),
        )
    }

    /// Every assigned ID for a whole file, in source order.
    pub fn for_file(&self, module: &str, file: &File) -> Vec<Assignment> {
        self.assign(module, &file.items)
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

    fn file(source: &str) -> File {
        let (tree, diagnostics) = parser::parse_text("a.warp", source);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        tree
    }

    #[test]
    fn an_id_is_the_prefix_and_twenty_six_base32_letters() {
        let id = id(Kind::Function, "header", "parse_header", 0);

        assert!(id.starts_with("w1:"), "{id}");
        assert_eq!(id.len(), 29);
        assert!(
            id[3..]
                .chars()
                .all(|character| "abcdefghijklmnopqrstuvwxyz234567".contains(character)),
            "{id}"
        );
    }

    #[test]
    fn a_record_follows_an_item_through_a_rename() {
        let record = Record {
            kind: Kind::Function,
            module: "a".to_owned(),
            birth: "parse_header".to_owned(),
            ordinal: 0,
            name: "parse".to_owned(),
            retired: false,
        };
        let registry = Registry {
            records: vec![(record.id(), record.clone())],
        };

        let renamed = file(
            "module a

fn parse(bytes: &Bytes) -> Int {
    1
}
",
        );
        let assigned = registry.for_file("a", &renamed);
        assert_eq!(assigned[0].id, record.id());
        assert!(assigned[0].registered);

        // The birth `parse_header` is taken, so text that reintroduces it is a
        // different item: an ID is never reused for a new one (contract §2).
        let born = file(
            "module a

fn parse_header() -> Int {
    0
}
",
        );
        assert_ne!(registry.for_file("a", &born)[0].id, record.id());
    }

    #[test]
    fn two_items_of_one_name_in_one_module_differ_by_ordinal() {
        let registry = Registry::default();
        let first = id(Kind::Function, "a", "f", 0);
        let second = id(Kind::Function, "a", "f", 1);
        assert_ne!(first, second);

        let tree = file("module a\n\nfn f() -> Int {\n    0\n}\n\nfn f() -> Int {\n    1\n}\n");
        let assigned = registry.for_file("a", &tree);
        assert_ne!(assigned[0].id, assigned[1].id);
        assert!(!assigned[0].registered);
    }

    #[test]
    fn a_record_reads_back_as_it_was_written() {
        let record = Record {
            kind: Kind::Type,
            module: "a::b".to_owned(),
            birth: "Header".to_owned(),
            ordinal: 2,
            name: "Header".to_owned(),
            retired: false,
        };

        assert_eq!(Record::from_json(&record.to_json()), Ok(record));
    }

    #[test]
    fn an_item_digest_changes_when_the_item_does_and_not_before() {
        let one = file("module a\n\nfn f() -> Int {\n    0\n}\n");
        let same = file("module a\n\nfn f() -> Int {\n    0\n}\n");
        let changed = file("module a\n\nfn f() -> Int {\n    1\n}\n");

        assert_eq!(item_digest(&one.items[0]), item_digest(&same.items[0]));
        assert_ne!(item_digest(&one.items[0]), item_digest(&changed.items[0]));
    }

    #[test]
    fn a_remark_placement_changes_the_item_digest() {
        let first =
            file("module a\n\nfn f() -> Int {\n    let x = 1 // note\n    let y = 2\n    x\n}\n");
        let second =
            file("module a\n\nfn f() -> Int {\n    let x = 1\n    let y = 2 // note\n    x\n}\n");

        assert_ne!(item_digest(&first.items[0]), item_digest(&second.items[0]));
    }

    #[test]
    fn a_revision_does_not_change_when_an_item_moves_inside_a_file() {
        let registry = Registry::default();
        let first = file("module a\n\nfn f() -> Int {\n    0\n}\n\nfn g() -> Int {\n    1\n}\n");
        let moved = file("module a\n\nfn g() -> Int {\n    1\n}\n\nfn f() -> Int {\n    0\n}\n");

        let revision_of = |tree: &File| {
            let items = registry
                .for_file("a", tree)
                .into_iter()
                .zip(tree.items.iter())
                .map(|(assignment, item)| (assignment.id, item_digest(item)))
                .collect();
            revision("a", &[("a".to_owned(), items)])
        };

        assert_eq!(revision_of(&first), revision_of(&moved));
    }

    #[test]
    fn a_revision_changes_when_an_item_does() {
        let registry = Registry::default();
        let first = file("module a\n\nfn f() -> Int {\n    0\n}\n");
        let changed = file("module a\n\nfn f() -> Int {\n    1\n}\n");

        let revision_of = |tree: &File| {
            let items = registry
                .for_file("a", tree)
                .into_iter()
                .zip(tree.items.iter())
                .map(|(assignment, item)| (assignment.id, item_digest(item)))
                .collect();
            revision("a", &[("a".to_owned(), items)])
        };

        assert_ne!(revision_of(&first), revision_of(&changed));
    }

    #[test]
    fn a_module_with_no_items_is_still_a_line_of_its_own() {
        let empty = revision("a", &[("a".to_owned(), Vec::new())]);
        let with_items = revision(
            "a",
            &[(
                "a".to_owned(),
                vec![(id(Kind::Function, "a", "f", 0), "sha256:0".to_owned())],
            )],
        );

        assert_ne!(empty, with_items);
    }
}
