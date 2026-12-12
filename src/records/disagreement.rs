//! A live record that disagrees with the tree: `WARP-E0508` ([identity.md] §4).
//!
//! It is reported and never reconciled: the toolchain cannot know whether the tree
//! or the record is right, and the two repairs are opposite ones — renaming the
//! item back, or retiring the record and giving the code a new birth
//! ([decision 0012]). Its span is the record's file and its three parameters say
//! what the record claims and what the tree holds ([decision 0014]).
//!
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [decision 0012]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0012-a-record-is-the-identity.md
//! [decision 0014]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0014-a-record-disagreement-spans-the-record.md

use serde_json::{Value, json};

use crate::identity::Kind;

use super::{DISAGREES, DISAGREES_TEMPLATE, Record, shown_path};

/// Where a diagnostic's documentation page lives ([diagnostics.md] §6).
const DOCS: &str = "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/";

/// A live record that does not name exactly one item ([identity.md] §4).
///
/// It carries the three parameters `WARP-E0508` promises: the ID its file's name
/// gives it, the record as its canonical text, and the items the tree holds at the
/// record's kind, module, and name — as their IDs and kinds, none where it holds
/// none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disagreement {
    /// The ID the record's file name gives it.
    pub id: String,
    /// The record's value.
    pub record: Record,
    /// The items the tree holds at the record's kind, module, and name.
    pub tree: Vec<(String, Kind)>,
}

impl Disagreement {
    /// The file the record lives in, as a diagnostic names it.
    pub fn file(&self) -> String {
        shown_path(&self.id)
    }

    /// The object of contract §6 that a client reads.
    ///
    /// The span names the record's file and covers the record's canonical text,
    /// which is the only file this finding is about ([decision 0014]).
    ///
    /// [decision 0014]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0014-a-record-disagreement-spans-the-record.md
    pub fn to_json(&self) -> Value {
        let record = self.record.to_json();
        let tree: Vec<Value> = self
            .tree
            .iter()
            .map(|(id, kind)| json!({ "item": id, "kind": kind.name() }))
            .collect();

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
        let tree: Vec<String> = self
            .tree
            .iter()
            .map(|(id, kind)| format!("{id} ({})", kind.name()))
            .collect();
        format!(
            "{}:0..{}: {DISAGREES} {DISAGREES_TEMPLATE} {} (tree [{}])",
            self.file(),
            self.record.to_json().len(),
            self.id,
            tree.join(", ")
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
        let held = (identity::id(Kind::Function, "a", "f", 0), Kind::Function);
        let found = Disagreement {
            id: id.clone(),
            record: record("a", "gone", 0, "gone"),
            tree: vec![held.clone()],
        };

        let object = found.to_json();
        let params = &object["message"]["params"];
        assert_eq!(object["code"], DISAGREES);
        assert_eq!(object["message"]["template"], DISAGREES_TEMPLATE);
        assert_eq!(params["item"], id);
        assert_eq!(params["record"], found.record.to_json());
        assert_eq!(params["tree"][0]["item"], held.0);
        assert_eq!(params["tree"][0]["kind"], "function");
        assert_eq!(object["span"]["file"], found.file());
        assert_eq!(object["span"]["from"], 0);
        assert_eq!(
            object["span"]["to"],
            found.record.to_json().len(),
            "the span covers the record's canonical text, not its line ending"
        );
        assert!(
            object.get("item").is_none(),
            "a record's span is a file's, so the top-level item is absent"
        );
    }

    #[test]
    fn a_disagreement_with_no_item_in_the_tree_says_none() {
        let id = identity::id(Kind::Function, "a", "gone", 0);
        let found = Disagreement {
            id,
            record: record("a", "gone", 0, "gone"),
            tree: Vec::new(),
        };

        assert_eq!(
            found.to_json()["message"]["params"]["tree"],
            json!([]),
            "an empty set is a list, not null"
        );
    }
}
