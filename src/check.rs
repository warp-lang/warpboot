//! Checking a package, and saying what was checked ([toolchain-api.md] §5).
//!
//! The unit of a check is the item, not the file: `checked` counts the items the
//! answer is about, `only` narrows that set to the items a client named, and
//! `incomplete` names an item the toolchain could not check and what it depended
//! on. Reading a package already gives every item its ID ([`package`]), so the
//! answer is built from that reading rather than from a walk over files.
//!
//! `only` narrows a check to the items it names: an item diagnostic answers
//! exactly the items asked about, and its span carries the item it is about
//! ([toolchain-api.md] §6 says `item` is present exactly when the span is an
//! item's). A diagnostic about a file carries no item to filter by, so it is
//! reported whatever `only` says rather than hidden; `checked` and `incomplete`
//! narrow as §5 says they do.
//!
//! [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [`package`]: crate::package

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::contract;
use crate::diagnostic::Diagnostic;
use crate::package::{Package, read_location};
use crate::records::Disagreement;

mod calls;
mod declarations;
mod moves;

/// Every item was checked and none has a diagnostic.
pub const OK: &str = "ok";
/// Everything that could be checked answered with at least one diagnostic.
pub const ERRORS: &str = "errors";
/// At least one item could not be checked; it is not a pass (contract §5).
pub const INCOMPLETE: &str = "incomplete";

/// What a client asked to check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The paths to read as packages; a file is a package of one, and a
    /// directory with no manifest above it is one package per file ([files.md]
    /// §3).
    ///
    /// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
    pub roots: Vec<PathBuf>,
    /// The items to check; empty means every item of every package read.
    pub only: Vec<String>,
}

/// One thing that could not be checked.
///
/// An item names the answer when one is known; a path names it when the failure
/// came before any item existed, which is what a missing root or a package that
/// could not be read is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incomplete {
    /// The item that could not be checked.
    pub item: Option<String>,
    /// The path that could not be read, when no item is known.
    pub path: Option<String>,
    /// What failed: the item it depended on, or why there is none.
    pub because: String,
}

impl Incomplete {
    /// An item that could not be checked.
    pub fn item(item: impl Into<String>, because: impl Into<String>) -> Self {
        Self {
            item: Some(item.into()),
            path: None,
            because: because.into(),
        }
    }

    /// A path that could not be read, before any item existed.
    pub fn path(path: &Path, because: impl Into<String>) -> Self {
        Self {
            item: None,
            path: Some(shown(path)),
            because: because.into(),
        }
    }

    /// The object a client reads ([toolchain-api.md] §5).
    ///
    /// [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
    pub fn to_json(&self) -> Value {
        match (&self.item, &self.path) {
            (Some(item), _) => json!({ "item": item, "because": self.because }),
            (None, Some(path)) => json!({ "path": path, "because": self.because }),
            (None, None) => json!({ "because": self.because }),
        }
    }
}

/// One diagnostic, from a file or from a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// A diagnostic about a file ([files.md] §5).
    ///
    /// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
    File(Diagnostic),
    /// A live record that names no item of its own ([identity.md] §4).
    ///
    /// [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
    Record(Disagreement),
}

impl Found {
    /// The path or item the finding is about, as a client shows it.
    ///
    /// An item diagnostic has no file to sort by, so its item ID stands where
    /// the path would; the two are unique within one answer.
    pub fn file(&self) -> String {
        match self {
            Self::File(diagnostic) => diagnostic
                .span
                .file_name()
                .or_else(|| diagnostic.span.item_id())
                .unwrap_or_default()
                .to_owned(),
            Self::Record(disagreement) => disagreement.file(),
        }
    }

    /// The first byte of the span.
    pub fn from(&self) -> usize {
        match self {
            Self::File(diagnostic) => diagnostic.span.from(),
            Self::Record(_) => 0,
        }
    }

    /// One past the last byte of the span.
    pub fn to(&self) -> usize {
        match self {
            Self::File(diagnostic) => diagnostic.span.to(),
            Self::Record(disagreement) => disagreement.record.to_json().len(),
        }
    }

    /// The catalogued code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::File(diagnostic) => diagnostic.code,
            Self::Record(_) => crate::records::DISAGREES,
        }
    }

    /// The object a client reads (contract §6).
    pub fn to_json(&self) -> Value {
        match self {
            Self::File(diagnostic) => diagnostic.to_json(),
            Self::Record(disagreement) => disagreement.to_json(),
        }
    }

    /// The one line a person reads when a client did not ask for JSON.
    pub fn to_line(&self) -> String {
        match self {
            Self::File(diagnostic) => diagnostic.to_line(),
            Self::Record(disagreement) => disagreement.to_line(),
        }
    }
}

/// One check's answer (contract §5, §9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// `ok`, `errors`, or `incomplete`.
    pub status: &'static str,
    /// Every diagnostic, sorted by file and span.
    pub diagnostics: Vec<Found>,
    /// The items checked.
    pub checked: usize,
    /// The items answered from a cache; there is no cache yet ([#94]).
    ///
    /// [#94]: https://github.com/warp-lang/warpboot/issues/94
    pub cached: usize,
    /// Every item, or path, that could not be checked.
    pub incomplete: Vec<Incomplete>,
}

impl Answer {
    /// The one response object a client reads (contract §5).
    pub fn to_json(&self) -> Value {
        json!({
            "contract": contract::CONTRACT,
            "status": self.status,
            "diagnostics": self
                .diagnostics
                .iter()
                .map(Found::to_json)
                .collect::<Vec<Value>>(),
            "checked": self.checked,
            "cached": self.cached,
            "incomplete": self
                .incomplete
                .iter()
                .map(Incomplete::to_json)
                .collect::<Vec<Value>>(),
        })
    }
}

/// Checks every item of every package a request names.
///
/// A package that holds a record disagreement holds no items, because the
/// toolchain cannot know which of the record and the tree is right, so it is
/// `incomplete` rather than a guess ([identity.md] §4). `incomplete` wins over
/// `errors`: some of what the client asked about is not known, and an agent must
/// not read that as a pass (contract §5).
///
/// [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
pub fn run(request: &Request) -> Answer {
    let mut diagnostics: Vec<Found> = Vec::new();
    let mut incomplete: Vec<Incomplete> = Vec::new();
    let mut packages: Vec<Package> = Vec::new();

    for root in &request.roots {
        if !root.exists() {
            incomplete.push(Incomplete::path(root, "no such path"));
            continue;
        }

        match read_location(root) {
            Ok(found) => packages.extend(found),
            Err(error) => incomplete.push(Incomplete::path(root, error.to_string())),
        }
    }

    let only: BTreeSet<&str> = request.only.iter().map(String::as_str).collect();
    let mut items: Vec<String> = Vec::new();
    for package in &packages {
        for disagreement in package.problems() {
            incomplete.push(Incomplete::item(
                &disagreement.id,
                contested_by(disagreement),
            ));
            diagnostics.push(Found::Record(disagreement.clone()));
        }

        for module in package.modules() {
            diagnostics.extend(module.problems.iter().cloned().map(Found::File));
            let index = calls::Index::of(module);

            for assigned in &module.items {
                items.push(assigned.id.clone());
                if only.is_empty() || only.contains(assigned.id.as_str()) {
                    diagnostics.extend(calls::check(&index, assigned).into_iter().map(Found::File));
                }
            }

            diagnostics.extend(moves::check(module, &only).into_iter().map(Found::File));
        }

        let declared = declarations::check(package, &only);
        diagnostics.extend(declared.into_iter().map(Found::File));
    }

    let checked = if only.is_empty() {
        items.len()
    } else {
        let checked = items.iter().filter(|id| only.contains(id.as_str())).count();

        if incomplete.is_empty() {
            for id in &request.only {
                if !items.iter().any(|item| item == id) {
                    incomplete.push(Incomplete::item(
                        id,
                        "the packages checked hold no item with that ID",
                    ));
                }
            }
        }

        checked
    };

    diagnostics.sort_by_cached_key(|found| {
        (
            found.file(),
            found.from(),
            found.to(),
            found.code().to_owned(),
        )
    });

    let status = if !incomplete.is_empty() {
        INCOMPLETE
    } else if !diagnostics.is_empty() {
        ERRORS
    } else {
        OK
    };

    Answer {
        status,
        diagnostics,
        checked,
        cached: 0,
        incomplete,
    }
}

/// What the record's item depends on and did not resolve ([identity.md] §4).
fn contested_by(disagreement: &Disagreement) -> String {
    match disagreement.tree.as_slice() {
        [] => "no item at this record's kind, module, and name".to_owned(),
        [(id, _)] => id.clone(),
        _ => "more than one item at this record's kind, module, and name".to_owned(),
    }
}

/// A path as a client shows it: `/` between segments.
fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A throwaway package under the system temp directory.
    struct Tree {
        root: PathBuf,
    }

    impl Tree {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("warpboot-check-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("the temp root is writable");
            Self { root }
        }

        fn write(&self, relative: &str, contents: &str) {
            let path = self.root.join(relative);
            fs::create_dir_all(path.parent().expect("a file has a directory"))
                .expect("the file's directory is writable");
            fs::write(path, contents).expect("the file is writable");
        }

        fn request(&self) -> Request {
            Request {
                roots: vec![self.root.clone()],
                only: Vec::new(),
            }
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    const TWO: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";

    #[test]
    fn checked_counts_items_rather_than_files() {
        let tree = Tree::new("items");
        tree.write("warp.toml", "name = \"items\"\n");
        tree.write("a.warp", TWO);
        tree.write("b.warp", "module b\n\nfn three() -> Int {\n    3\n}\n");

        let answer = run(&tree.request());

        assert_eq!(answer.status, OK);
        assert_eq!(answer.checked, 3);
        assert_eq!(answer.cached, 0, "there is no cache yet");
        assert!(answer.diagnostics.is_empty());
        assert!(answer.incomplete.is_empty());
    }

    #[test]
    fn the_answer_object_carries_what_the_contract_names() {
        let tree = Tree::new("object");
        tree.write("a.warp", TWO);

        let object = run(&tree.request()).to_json();

        assert_eq!(object["contract"], contract::CONTRACT);
        assert_eq!(object["status"], OK);
        assert_eq!(object["checked"], 2);
        assert_eq!(object["cached"], 0);
        assert_eq!(object["incomplete"], json!([]));
    }

    #[test]
    fn a_path_that_does_not_exist_is_named_as_a_path() {
        let tree = Tree::new("missing");
        let answer = run(&Request {
            roots: vec![tree.root.join("gone")],
            only: Vec::new(),
        });

        assert_eq!(answer.status, INCOMPLETE);
        assert_eq!(answer.incomplete.len(), 1);
        assert_eq!(answer.incomplete[0].because, "no such path");
        assert!(answer.incomplete[0].path.is_some());
        assert!(answer.incomplete[0].item.is_none());
    }

    #[test]
    fn only_selects_the_items_it_names() {
        let tree = Tree::new("only");
        tree.write("a.warp", TWO);

        let package = Package::read(&tree.root).expect("the package reads");
        let id = package.modules()[0].items[1].id.clone();

        let answer = run(&Request {
            roots: vec![tree.root.clone()],
            only: vec![id.clone()],
        });

        assert_eq!(answer.status, OK);
        assert_eq!(answer.checked, 1);
        assert!(answer.incomplete.is_empty(), "{}", answer.incomplete.len());
    }

    #[test]
    fn only_naming_no_item_is_incomplete_not_ok() {
        let tree = Tree::new("only-missing");
        tree.write("a.warp", TWO);

        let answer = run(&Request {
            roots: vec![tree.root.clone()],
            only: vec!["w1:00000000000000000000000000".to_owned()],
        });

        assert_eq!(answer.status, INCOMPLETE);
        assert_eq!(answer.checked, 0);
        assert_eq!(
            answer.incomplete[0].item.as_deref(),
            Some("w1:00000000000000000000000000")
        );
    }

    #[test]
    fn a_module_that_disagrees_with_its_file_is_reported_and_keeps_its_items() {
        let tree = Tree::new("mismatch");
        tree.write("warp.toml", "name = \"mismatch\"\n");
        tree.write(
            "check/scan.warp",
            "module lexer::scan\n\nfn one() -> Int {\n    1\n}\n",
        );

        let answer = run(&tree.request());

        assert_eq!(answer.status, ERRORS);
        assert_eq!(answer.checked, 1, "the item belongs to the module's path");
        assert_eq!(answer.diagnostics.len(), 1);
        let object = answer.diagnostics[0].to_json();
        assert_eq!(object["code"], "WARP-E0303");
        assert_eq!(object["span"]["file"], "check/scan.warp");
        assert_eq!(
            object["message"]["params"],
            json!({ "declared": "lexer::scan", "derived": "check::scan" })
        );
    }

    #[test]
    fn a_record_that_disagrees_names_the_item_and_what_it_contested() {
        let tree = Tree::new("disagreement");
        tree.write("warp.toml", "name = \"disagreement\"\n");
        tree.write("a.warp", "module a\n\nfn one() -> Int {\n    1\n}\n");

        let gone = crate::identity::id(crate::identity::Kind::Function, "a", "gone", 0);
        let record = crate::records::Record {
            kind: crate::identity::Kind::Function,
            birth_module: "a".to_owned(),
            birth_name: "gone".to_owned(),
            ordinal: 0,
            module: "a".to_owned(),
            name: "gone".to_owned(),
            retired: false,
        };
        crate::records::Registry::write(&tree.root, &gone, &record).expect("the record is written");

        let answer = run(&tree.request());

        assert_eq!(answer.status, INCOMPLETE);
        assert_eq!(answer.checked, 0, "a disagreeing package holds no items");
        assert_eq!(answer.incomplete.len(), 1);
        assert_eq!(answer.incomplete[0].item.as_deref(), Some(gone.as_str()));
        assert_eq!(
            answer.incomplete[0].because,
            "no item at this record's kind, module, and name"
        );
        assert!(
            answer
                .diagnostics
                .iter()
                .any(|found| found.code() == "WARP-E0508"),
            "the disagreement is still a diagnostic"
        );
    }
}
