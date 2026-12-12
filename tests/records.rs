//! Identity read from the records: a clone, a disagreement, and a merge.
//!
//! [Decision 0012] makes `ids/*.id` the identity rather than a cache of it: an
//! item's ID is the name of its record file, an item no live record names gets a
//! birth, and a live record that names no item of its own is `WARP-E0508`
//! ([identity.md] §4). These tests are the three claims that follow from it — a
//! checkout reproduces every ID, a disagreement is refused with both of its sides,
//! and `merge-check` can tell a rename from a delete plus a birth — each one
//! written so that it fails against a compiler that derives IDs from text.
//!
//! [Decision 0012]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0012-a-record-is-the-identity.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use warpboot::identity::{self, Kind};
use warpboot::merge_check::{self, Answer, Request};
use warpboot::package::Package;
use warpboot::records::{Record, Registry};

const MANIFEST: &str = "name = \"header\"\n";

const ONE: &str = "module a\n\nfn one() -> Int {\n    1\n}\n";
const BOTH: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";
const UNO_AND_TWO: &str =
    "module a\n\nfn uno() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";
const ONE_EDITED: &str =
    "module a\n\nfn one() -> Int {\n    10\n}\n\nfn two() -> Int {\n    2\n}\n";
const UNO_EDITED: &str =
    "module a\n\nfn uno() -> Int {\n    10\n}\n\nfn two() -> Int {\n    2\n}\n";
const TWO_ONES: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn one() -> Int {\n    2\n}\n";

/// A throwaway directory of Warp source and records.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "warpboot-records-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        Self { root }
    }

    /// A tree with a manifest and the files given as `(path, text)`.
    fn with(name: &str, files: &[(&str, &str)], records: &[(String, Record)]) -> Self {
        let tree = Self::new(name);
        tree.write("warp.toml", MANIFEST);
        for (path, text) in files {
            tree.write(path, text);
        }
        for (id, record) in records {
            Registry::write(&tree.root, id, record).expect("the record is writable");
        }
        tree
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("a file has a directory"))
            .expect("the directory is writable");
        fs::write(path, contents).expect("the file is writable");
    }

    fn package(&self) -> Package {
        Package::read(&self.root).expect("the package reads")
    }

    /// Every record file the tree holds, by name, as it stands.
    fn records(&self) -> Vec<(String, String)> {
        let Ok(entries) = fs::read_dir(self.root.join("ids")) else {
            return Vec::new();
        };
        let mut records: Vec<(String, String)> = entries
            .filter_map(Result::ok)
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    fs::read_to_string(entry.path()).expect("a record reads"),
                )
            })
            .collect();
        records.sort();
        records
    }

    fn id(&self, name: &str) -> String {
        let package = self.package();
        item(&package, name).id.clone()
    }

    fn request(&self, ours: &Tree, theirs: &Tree, merged: &Tree) -> Request {
        Request {
            common: self.root.clone(),
            ours: ours.root.clone(),
            theirs: theirs.root.clone(),
            merge: Some(merged.root.clone()),
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The one item named `name`, wherever it is.
fn item<'a>(package: &'a Package, name: &str) -> &'a warpboot::package::Assigned {
    package
        .modules()
        .iter()
        .flat_map(|module| module.items.iter())
        .find(|item| item.item.name() == name)
        .unwrap_or_else(|| panic!("no item is named {name}"))
}

/// A function's record, as registration writes one.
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

/// Copies a directory tree, which is what a clone hands a reader.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the copy's directory is writable");
    for entry in fs::read_dir(from)
        .expect("the tree reads")
        .filter_map(Result::ok)
    {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("a file is copied");
        }
    }
}

fn codes(answer: &Answer) -> Vec<&'static str> {
    answer
        .diagnostics
        .iter()
        .map(|finding| finding.code)
        .collect()
}

fn named(answer: &Answer) -> Vec<&str> {
    answer
        .diagnostics
        .iter()
        .map(|finding| finding.item.as_str())
        .collect()
}

/// The ID an item has after a move is the one its record's file name gives it.
#[test]
fn a_clone_reproduces_every_id_from_the_records() {
    let tree = Tree::with("clone", &[("a.warp", ONE)], &[]);
    let born = tree.package();
    let one = item(&born, "one").id.clone();
    let record = item(&born, "one").record.clone();
    assert_eq!(
        one,
        identity::id(Kind::Function, "a", "one", 0),
        "an unregistered item gets its birth"
    );
    Registry::write(&tree.root, &one, &record).expect("the record is writable");

    // The item moves to another module: the record's `module` is rewritten and its
    // file's name — the ID — is left alone ([identity.md] §3). Re-deriving from the
    // record's fields would give the new module's birth instead.
    tree.write("a.warp", "module a\n");
    tree.write("b.warp", ONE);
    let mut moved = record.clone();
    moved.module = "b".to_owned();
    Registry::write(&tree.root, &one, &moved).expect("the record is writable");

    let after = tree.package();
    assert_eq!(item(&after, "one").id, one, "a move keeps the ID");
    assert_ne!(
        one,
        identity::id(Kind::Function, "b", "one", 0),
        "the moved item's ID is not its new module's birth"
    );
    assert!(after.problems().is_empty(), "{:?}", after.problems());

    // A clone is the files and nothing else, so the copy is the whole answer.
    let clone = Tree::new("clone-copy");
    copy(&tree.root, &clone.root);
    let records = tree.records();
    drop(tree);

    let cloned = clone.package();
    assert!(cloned.problems().is_empty(), "a clone reads");
    assert_eq!(
        item(&cloned, "one").id,
        one,
        "the clone's ID is the record's"
    );
    assert_eq!(
        clone.records(),
        records,
        "the records are the identity, byte for byte"
    );
}

/// A live record that names no item is refused, with both sides of the disagreement.
#[test]
fn a_record_that_names_no_item_is_e0508_and_reads_nothing_further() {
    let gone = identity::id(Kind::Function, "a", "gone", 0);
    let tree = Tree::with(
        "disagrees",
        &[("a.warp", ONE)],
        &[(gone.clone(), record("a", "gone", 0, "gone"))],
    );

    let package = tree.package();
    assert!(
        package
            .modules()
            .iter()
            .all(|module| module.items.is_empty()),
        "a disagreement reads nothing further"
    );

    let problems = package.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    let object = problems[0].to_json();
    assert_eq!(object["code"], "WARP-E0508");
    assert_eq!(object["message"]["template"], "record-disagrees-with-tree");
    assert_eq!(object["message"]["params"]["item"], gone);
    assert_eq!(
        object["message"]["params"]["record"],
        record("a", "gone", 0, "gone").to_json(),
        "the record's value"
    );
    assert_eq!(
        object["message"]["params"]["tree"],
        json!([]),
        "the tree holds no item at the record's kind, module, and name"
    );
    assert_eq!(
        object["span"]["file"],
        format!("ids/{}.id", &gone[3..]),
        "the record's own file"
    );
}

/// Two live records that name one item are both refused, and each names it.
#[test]
fn two_live_records_that_name_one_item_name_it_from_both_sides() {
    let one = identity::id(Kind::Function, "a", "one", 0);
    let other = identity::id(Kind::Function, "a", "first", 0);
    let tree = Tree::with(
        "shared",
        &[("a.warp", ONE)],
        &[
            (one.clone(), record("a", "one", 0, "one")),
            (other.clone(), record("a", "first", 0, "one")),
        ],
    );

    let package = tree.package();
    let problems = package.problems();
    assert_eq!(problems.len(), 2, "{problems:?}");
    for problem in problems {
        assert_eq!(problem.tree, vec![(one.clone(), Kind::Function)]);
    }
}

/// Two items of one kind and name in one module are both named by the diagnostic.
#[test]
fn a_disagreement_names_every_item_at_the_record_s_place() {
    let one = identity::id(Kind::Function, "a", "one", 0);
    let tree = Tree::with(
        "two-at-one-place",
        &[("a.warp", TWO_ONES)],
        &[(one.clone(), record("a", "one", 0, "one"))],
    );
    let package = tree.package();
    let problems = package.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");

    let object = problems[0].to_json();
    let held = object["message"]["params"]["tree"]
        .as_array()
        .expect("the tree is a list");
    assert_eq!(held.len(), 2, "{object}");
    for item in held {
        assert_eq!(item["item"], one, "both items carry the record's ID");
        assert_eq!(item["kind"], "function");
    }
}

/// The toolchain refuses the package rather than answering about it.
#[test]
fn merge_check_cannot_decide_a_tree_whose_records_disagree() {
    let gone = identity::id(Kind::Function, "a", "gone", 0);
    let common = Tree::with("refuse-common", &[("a.warp", ONE)], &[]);
    let ours = Tree::with(
        "refuse-ours",
        &[("a.warp", ONE)],
        &[(gone.clone(), record("a", "gone", 0, "gone"))],
    );
    let theirs = Tree::with("refuse-theirs", &[("a.warp", ONE)], &[]);
    let merged = Tree::with("refuse-merged", &[("a.warp", ONE)], &[]);

    let answer = merge_check::check(&common.request(&ours, &theirs, &merged));

    assert_eq!(
        answer.status,
        merge_check::INCOMPLETE,
        "{}",
        answer.to_json()
    );
    let codes: Vec<&str> = answer
        .incomplete
        .iter()
        .map(|(_, code)| code.as_str())
        .collect();
    assert_eq!(codes, ["WARP-E0508"]);
}

/// A rename is one item's edit, so a rename and an edit of that item are refused
/// as one item touched twice — not as a deletion beside a birth.
#[test]
fn merge_check_reads_a_rename_as_one_edit_and_refuses_it_beside_an_edit() {
    let one = identity::id(Kind::Function, "a", "one", 0);
    let two = identity::id(Kind::Function, "a", "two", 0);
    let base = [
        (one.clone(), record("a", "one", 0, "one")),
        (two.clone(), record("a", "two", 0, "two")),
    ];
    let mut renamed = base.clone();
    renamed[0].1.name = "uno".to_owned();

    let common = Tree::with("rename-common", &[("a.warp", BOTH)], &base);
    let ours = Tree::with("rename-ours", &[("a.warp", UNO_AND_TWO)], &renamed);
    let theirs = Tree::with("rename-theirs", &[("a.warp", ONE_EDITED)], &base);
    let merged = Tree::with("rename-merged", &[("a.warp", UNO_EDITED)], &renamed);

    let answer = merge_check::check(&common.request(&ours, &theirs, &merged));
    assert_eq!(answer.status, merge_check::ERRORS, "{}", answer.to_json());
    assert_eq!(codes(&answer), ["WARP-E0502"], "one item, touched twice");
    assert_eq!(named(&answer), [one.as_str()], "the ID is the record's");

    // The same four trees carry no records: the rename is then a birth and the edit
    // is beside a deletion, which is the other reading of the same text.
    let bare = |name: &str, text: &str| Tree::with(name, &[("a.warp", text)], &[]);
    let common = bare("bare-common", BOTH);
    let ours = bare("bare-ours", UNO_AND_TWO);
    let theirs = bare("bare-theirs", ONE_EDITED);
    let merged = bare("bare-merged", UNO_EDITED);

    let answer = merge_check::check(&common.request(&ours, &theirs, &merged));
    assert_eq!(codes(&answer), ["WARP-E0501"], "an edit beside a deletion");
}

/// A rename on one side and an unrelated edit on the other compose, and the
/// composed state is the merge's tree with the same IDs.
#[test]
fn a_rename_and_an_edit_of_two_items_compose_and_keep_every_id() {
    let one = identity::id(Kind::Function, "a", "one", 0);
    let two = identity::id(Kind::Function, "a", "two", 0);
    let base = [
        (one.clone(), record("a", "one", 0, "one")),
        (two.clone(), record("a", "two", 0, "two")),
    ];
    let mut renamed = base.clone();
    renamed[0].1.name = "uno".to_owned();
    let edited = "module a\n\nfn uno() -> Int {\n    1\n}\n\nfn two() -> Int {\n    20\n}\n";

    let common = Tree::with("compose-common", &[("a.warp", BOTH)], &base);
    let ours = Tree::with("compose-ours", &[("a.warp", UNO_AND_TWO)], &renamed);
    let theirs = Tree::with(
        "compose-theirs",
        &[(
            "a.warp",
            "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    20\n}\n",
        )],
        &base,
    );
    let merged = Tree::with("compose-merged", &[("a.warp", edited)], &renamed);

    let answer = merge_check::check(&common.request(&ours, &theirs, &merged));

    assert_eq!(answer.status, merge_check::OK, "{}", answer.to_json());
    assert_eq!(answer.merge, answer.merged);
    assert!(answer.diagnostics.is_empty(), "{:?}", answer.diagnostics);
    assert!(answer.differing.is_empty(), "{:?}", answer.differing);
    assert_eq!(
        merged.id("uno"),
        one,
        "the renamed item still has the record's ID"
    );
    assert_eq!(merged.id("two"), two);
}

/// The seven keys, in §3's order, with the example the spec gives.
#[test]
fn a_record_is_the_seven_keys_in_the_order_the_spec_names() {
    let record = Record {
        kind: Kind::Function,
        birth_module: "header".to_owned(),
        birth_name: "parse_header".to_owned(),
        ordinal: 0,
        module: "http".to_owned(),
        name: "read_header".to_owned(),
        retired: false,
    };
    assert_eq!(
        record.to_json(),
        "{\"kind\":\"function\",\"birth_module\":\"header\",\"birth_name\":\"parse_header\",\"ordinal\":0,\"module\":\"http\",\"name\":\"read_header\",\"retired\":false}"
    );
    assert_eq!(record.to_json().len(), 136, "the length §4.3's span covers");
    assert_eq!(Record::from_json(&record.to_json()), Ok(record));
}

/// A record from before the split is refused, not read as a birth where it stands.
#[test]
fn a_record_without_a_birth_fact_is_refused() {
    let no_module = "{\"kind\":\"function\",\"module\":\"a\",\"birth_name\":\"one\",\"ordinal\":0,\"name\":\"one\",\"retired\":false}";
    assert_eq!(
        Record::from_json(no_module),
        Err("a record has no `birth_module`".to_owned())
    );

    let old = "{\"kind\":\"function\",\"birth_module\":\"a\",\"module\":\"a\",\"birth\":\"one\",\"ordinal\":0,\"name\":\"one\",\"retired\":false}";
    assert_eq!(
        Record::from_json(old),
        Err("a record has no `birth_name`".to_owned())
    );
}

/// The refusal reaches a user as the file that could not be read.
#[test]
fn a_record_missing_a_birth_fact_stops_the_package_from_reading() {
    let tree = Tree::with("old-record", &[("a.warp", ONE)], &[]);
    let one = item(&tree.package(), "one").id.clone();
    tree.write(
        &format!("ids/{}.id", &one[3..]),
        "{\"kind\":\"function\",\"module\":\"a\",\"birth\":\"one\",\"ordinal\":0,\"name\":\"one\",\"retired\":false}\n",
    );

    let error = Package::read(&tree.root).expect_err("a record without a birth fact is refused");
    let shown = error.to_string().replace('\\', "/");
    assert!(shown.contains("a record has no `birth_module`"), "{shown}");
    assert!(shown.contains(&format!("ids/{}.id", &one[3..])), "{shown}");
}

/// A moved item keeps claiming its birth ordinal, so code re-created in its birth
/// module gets the next ordinal and a different ID (warp#155).
#[test]
fn a_moved_item_keeps_its_ordinal_for_the_code_recreated_in_its_birth_module() {
    let tree = Tree::with("moved-ordinal", &[("a.warp", ONE)], &[]);
    let born = tree.package();
    let one = item(&born, "one").id.clone();
    let mut moved = item(&born, "one").record.clone();
    assert_eq!(moved.birth_module, "a");
    assert_eq!(moved.birth_name, "one");

    tree.write("a.warp", "module a\n");
    tree.write("b.warp", "module b\n\nfn one() -> Int {\n    1\n}\n");
    moved.module = "b".to_owned();
    Registry::write(&tree.root, &one, &moved).expect("the record is writable");

    tree.write("a.warp", ONE);
    let after = tree.package();
    assert!(after.problems().is_empty(), "{:?}", after.problems());

    let still_moved = &after.module("b").expect("the module b reads").items[0];
    assert_eq!(still_moved.id, one, "a move keeps the ID");
    assert_eq!(
        still_moved.record.birth_module, "a",
        "the record says where the item was born"
    );

    let replenished = &after.module("a").expect("the module a reads").items[0];
    assert_eq!(
        replenished.id,
        identity::id(Kind::Function, "a", "one", 1),
        "the ordinal the moved item was born with is not free"
    );
    assert_ne!(replenished.id, one, "an ID is never reused");
}
