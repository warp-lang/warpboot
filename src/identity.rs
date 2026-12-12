//! Item identity, digests, and revisions ([identity.md]).
//!
//! An item's ID depends only on the identity it was born with — its kind, its
//! module, its name, and an ordinal — so a rename, a move, or any change to its
//! body leaves it alone. Everything else is a digest over the canonical bytes of
//! [grammar.md] §7, which is why [canonical](crate::canonical) and this module
//! are the two halves of one promise: two implementations that agree on a tree
//! agree on every ID, digest, and revision in it.
//!
//! An ID is derived in exactly one situation: an item is *born*, and has no
//! record yet. Every other ID is read from the record committed beside the tree
//! ([records](crate::records), [identity.md] §4), which is the identity and not a
//! cache of it ([decision 0012]).
//!
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [decision 0012]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0012-a-record-is-the-identity.md

use sha2::{Digest, Sha256};

use crate::canonical;
use crate::tree::Item;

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

/// The ID a birth derives ([identity.md] §2).
///
/// This is the only place an ID is computed from what an item is: a new item has
/// no record to be read from, and the record this produces is the one the package
/// then holds.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;
    use crate::tree::File;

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

    /// A file's items as a revision takes them, with the birth each would have.
    fn revision_of(tree: &File) -> String {
        let items = tree
            .items
            .iter()
            .map(|item| (id(Kind::of(item), "a", item.name(), 0), item_digest(item)))
            .collect();
        revision("a", &[("a".to_owned(), items)])
    }

    #[test]
    fn a_revision_does_not_change_when_an_item_moves_inside_a_file() {
        let first = file("module a\n\nfn f() -> Int {\n    0\n}\n\nfn g() -> Int {\n    1\n}\n");
        let moved = file("module a\n\nfn g() -> Int {\n    1\n}\n\nfn f() -> Int {\n    0\n}\n");

        assert_eq!(revision_of(&first), revision_of(&moved));
    }

    #[test]
    fn a_revision_changes_when_an_item_does() {
        let first = file("module a\n\nfn f() -> Int {\n    0\n}\n");
        let changed = file("module a\n\nfn f() -> Int {\n    1\n}\n");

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
