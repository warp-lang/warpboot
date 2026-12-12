//! A live record that disagrees with the tree: `WARP-E0508` ([identity.md] §4).
//!
//! It is reported and never reconciled: the toolchain cannot know whether the tree
//! or the record is right, and the two repairs are opposite ones — renaming the
//! item back, or retiring the record and giving the code a new birth
//! ([decision 0012]). It carries the three parameters the spec promises, and
//! chooses neither of the two readings.
//!
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [decision 0012]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0012-a-record-is-the-identity.md

use serde_json::{Value, json};

use crate::identity::Kind;

use super::{DISAGREES, DISAGREES_TEMPLATE, Record, shown_path};

/// Where a diagnostic's documentation page lives ([diagnostics.md] §6).
const DOCS: &str = "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/";

/// A live record that does not name exactly one item ([identity.md] §4).
///
/// It carries the three parameters `WARP-E0508` promises: the ID its file's name
/// gives it, the record as its value, and the item the tree holds at the record's
/// module and name — as its ID and kind, or nothing where it holds none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disagreement {
    /// The ID the record's file name gives it.
    pub id: String,
    /// The record's value.
    pub record: Record,
    /// The item the tree holds at the record's module and name.
    pub tree: Option<(String, Kind)>,
}

impl Disagreement {
    /// The file the record lives in, as a diagnostic names it.
    pub fn file(&self) -> String {
        shown_path(&self.id)
    }

    /// The object of contract §6 that a client reads.
    ///
    /// The span names the record's file, which is the only file this finding is
    /// about; it covers the record. What an `E0508` span should name is not
    /// settled (warp#154), and the parameters carry everything §4 promises.
    ///
    /// [warp#154]: https://github.com/warp-lang/warp/issues/154
    pub fn to_json(&self) -> Value {
        let record = self.record.to_json();
        let tree = self.tree.as_ref().map_or(
            Value::Null,
            |(id, kind)| json!({ "item": id, "kind": kind.name() }),
        );

        json!({
            "code": DISAGREES,
            "severity": "error",
            "span": { "file": self.file(), "from": 0, "to": record.len() },
            "message": {
                "template": DISAGREES_TEMPLATE,
                "params": { "item": self.id, "record": record, "tree": tree },
            },
            "docs": format!("{DOCS}{DISAGREES}.md"),
            "related": [],
        })
    }

    /// The one line a person reads.
    pub fn to_line(&self) -> String {
        let tree = match &self.tree {
            Some((id, kind)) => format!("{id} ({})", kind.name()),
            None => "null".to_owned(),
        };
        format!(
            "{}:0..{}: {DISAGREES} {DISAGREES_TEMPLATE} {} (tree {tree})",
            self.file(),
            self.record.to_json().len(),
            self.id
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity;

    fn record(module: &str, birth: &str, ordinal: u32, name: &str) -> Record {
        Record {
            kind: Kind::Function,
            birth_module: module.to_owned(),
            birth_name: birth.to_owned(),
            ordinal,
            module: module.to_owned(),
            name: name.to_owned(),
            retired: false,
        }
    }

    #[test]
    fn a_disagreement_carries_its_three_parameters() {
        let id = identity::id(Kind::Function, "a", "gone", 0);
        let found = Disagreement {
            id: id.clone(),
            record: record("a", "gone", 0, "gone"),
            tree: Some((identity::id(Kind::Function, "a", "f", 0), Kind::Function)),
        };

        let object = found.to_json();
        let params = &object["message"]["params"];
        assert_eq!(object["code"], DISAGREES);
        assert_eq!(object["message"]["template"], DISAGREES_TEMPLATE);
        assert_eq!(params["item"], id);
        assert_eq!(params["record"], found.record.to_json());
        assert_eq!(params["tree"]["kind"], "function");
        assert_eq!(object["span"]["file"], found.file());
    }

    #[test]
    fn a_disagreement_with_no_item_in_the_tree_says_null() {
        let id = identity::id(Kind::Function, "a", "gone", 0);
        let found = Disagreement {
            id,
            record: record("a", "gone", 0, "gone"),
            tree: None,
        };

        assert_eq!(found.to_json()["message"]["params"]["tree"], Value::Null);
    }
}
