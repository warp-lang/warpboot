//! A patch, applied: all of it or none of it.
//!
//! The cases here are the contract's §4 and [decision 0010] read as behaviour:
//! an edit whose `expect` is stale refuses the patch, a refused patch writes
//! nothing, a delete is checked against the state the patch produces, and a
//! rename keeps the ID while it moves the digest and the revision.
//!
//! [decision 0010]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0010-a-rename-and-a-deletion-are-edits-of-their-own.md

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use warpboot::package::Package;
use warpboot::patch::{self, Outcome, Rejection};

const TWO_FUNCTIONS: &str =
    "module a\n\nfn caller() -> Int {\n    callee()\n}\n\nfn callee() -> Int {\n    1\n}\n";

/// A throwaway package under the system temp directory.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("warpboot-patch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        Self { root }
    }

    fn with(name: &str, source: &str) -> Self {
        let tree = Self::new(name);
        tree.write("warp.toml", "name = \"header\"\n");
        tree.write("a.warp", source);
        tree
    }

    fn write(&self, relative: &str, contents: &str) {
        fs::write(self.root.join(relative), contents).expect("the file is writable");
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.root.join(relative)).expect("the file reads")
    }

    fn package(&self) -> Package {
        Package::read(&self.root).expect("the package reads")
    }

    fn id(&self, name: &str) -> String {
        let package = self.package();
        package
            .modules()
            .iter()
            .flat_map(|module| module.items.iter())
            .find(|item| item.item.name() == name)
            .unwrap_or_else(|| panic!("no item is named {name}"))
            .id
            .clone()
    }

    fn digest(&self, name: &str) -> String {
        let package = self.package();
        package
            .modules()
            .iter()
            .flat_map(|module| module.items.iter())
            .find(|item| item.item.name() == name)
            .unwrap_or_else(|| panic!("no item is named {name}"))
            .digest
            .clone()
    }

    /// Every record file the package holds, by name, as it stands.
    fn records(&self) -> Vec<(String, String)> {
        let dir = self.root.join("ids");
        let Ok(entries) = fs::read_dir(dir) else {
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

    /// Everything the package holds, so a test can say nothing was written.
    fn everything(&self) -> Vec<(String, String)> {
        let mut files = Vec::new();
        walk(&self.root, &self.root, &mut files);
        files.sort();
        files
    }
}

fn walk(root: &Path, at: &Path, files: &mut Vec<(String, String)>) {
    let Ok(entries) = fs::read_dir(at) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, files);
        } else {
            let shown = path
                .strip_prefix(root)
                .expect("a file is under the root")
                .to_string_lossy()
                .replace('\\', "/");
            files.push((shown, fs::read_to_string(&path).unwrap_or_default()));
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The canonical node of `part` in a function parsed from `source`.
fn node(source: &str, part: &str) -> Value {
    let (file, diagnostics) = warpboot::parser::parse_text("a.warp", source);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let bytes: Value =
        serde_json::from_str(&warpboot::canonical::item(&file.items[0])).expect("JSON");
    bytes[part].clone()
}

fn body(value: &str) -> Value {
    node(
        &format!("module a\n\nfn made() -> Int {{\n    {value}\n}}\n"),
        "body",
    )
}

fn example(name: &str) -> Value {
    node(
        &format!(
            "module a\n\nfn made() -> Int {{\n    1\n}}\n\nexample \"{name}\" {{\n    1\n}}\n"
        ),
        "examples",
    )[0]
    .clone()
}

/// The request object §4 gives for `edits`.
fn request(revision: &str, edits: Vec<Value>) -> Value {
    json!({
        "op": "patch",
        "contract": "3.0.0",
        "request_id": "a3f1c2d0",
        "revision": revision,
        "edits": edits,
    })
}

fn apply(tree: &Tree, edits: Vec<Value>) -> Outcome {
    let revision = tree.package().revision();
    let parsed = patch::request(&request(&revision, edits)).expect("the request reads");
    patch::apply(&tree.root, &parsed).expect("the patch runs")
}

fn codes(outcome: &Outcome) -> Vec<&'static str> {
    outcome
        .rejections
        .iter()
        .map(|rejection| rejection.code)
        .collect()
}

#[test]
fn a_patch_applies_every_edit_and_returns_the_revision_it_produced() {
    let tree = Tree::with("applies", TWO_FUNCTIONS);
    let before = tree.package().revision();
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![json!({
            "item": callee,
            "expect": tree.digest("callee"),
            "replace": "body",
            "with": body("2"),
        })],
    );

    assert!(outcome.applied(), "{:?}", outcome.rejections);
    assert_ne!(outcome.revision, before, "an edit moves the revision");
    assert_eq!(
        outcome.revision,
        tree.package().revision(),
        "the files say so"
    );
    assert_eq!(outcome.digests.len(), 1);
    assert_eq!(
        outcome.digests[0],
        Some(tree.digest("callee")),
        "the digest the edit produced"
    );
    assert!(
        tree.read("a.warp")
            .contains("fn callee() -> Int {\n    2\n}")
    );
    assert!(
        tree.records()
            .iter()
            .any(|(_, record)| record.contains("\"name\":\"callee\"")),
        "an edit registers the item it included"
    );
}

#[test]
fn one_stale_expectation_refuses_the_patch_and_writes_nothing() {
    let tree = Tree::with("stale", TWO_FUNCTIONS);
    let everything = tree.everything();
    let revision = tree.package().revision();
    let caller = tree.id("caller");
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![
            json!({
                "item": caller,
                "expect": tree.digest("caller"),
                "replace": "body",
                "with": body("2"),
            }),
            json!({
                "item": callee,
                "expect": "sha256:0000",
                "replace": "body",
                "with": body("3"),
            }),
        ],
    );

    assert_eq!(codes(&outcome), ["WARP-E0502"]);
    assert_eq!(outcome.rejections[0].edit, 1, "the edit that was refused");
    assert_eq!(outcome.revision.as_str(), revision, "the carried revision");
    assert!(
        outcome.rejections[0]
            .current
            .as_deref()
            .is_some_and(|current| current.contains("\"name\":\"callee\"")),
        "the item as it is now"
    );
    assert!(outcome.digests.is_empty(), "no edit produced a tree");
    assert_eq!(tree.everything(), everything, "nothing was written");
}

#[test]
fn deleting_a_caller_and_its_callee_together_is_one_change() {
    let tree = Tree::with("together", TWO_FUNCTIONS);
    let before = tree.package().revision();
    let caller = tree.id("caller");
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![
            json!({ "item": callee, "expect": tree.digest("callee"), "delete": null }),
            json!({ "item": caller, "expect": tree.digest("caller"), "delete": null }),
        ],
    );

    assert!(outcome.applied(), "{:?}", outcome.rejections);
    assert_eq!(
        outcome.digests,
        vec![None, None],
        "a delete produces no tree and no digest"
    );
    assert_ne!(outcome.revision, before);
    assert_eq!(tree.read("a.warp"), "module a\n");
    let retired = tree.records();
    assert_eq!(retired.len(), 2, "both records stay, retired");
    assert!(
        retired
            .iter()
            .all(|(_, record)| record.contains("\"retired\":true"))
    );
}

#[test]
fn deleting_a_callee_the_caller_still_names_is_refused() {
    let tree = Tree::with("referenced", TWO_FUNCTIONS);
    let everything = tree.everything();
    let revision = tree.package().revision();
    let caller = tree.id("caller");
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![json!({ "item": callee, "expect": tree.digest("callee"), "delete": null })],
    );

    assert_eq!(codes(&outcome), ["WARP-E0507"]);
    assert_eq!(outcome.revision.as_str(), revision);
    let rejection: &Rejection = &outcome.rejections[0];
    assert_eq!(rejection.edit, 0);
    assert_eq!(rejection.template, "item-still-referenced");
    assert_eq!(rejection.item.as_deref(), Some(callee.as_str()));

    let related = &rejection.related[0];
    assert_eq!(related.item, caller, "the item that still names it");
    let package = tree.package();
    let (_, named) = package.item(&caller).expect("the caller");
    let mut text = String::new();
    warpboot::printer::item_text(&mut text, &named.item);
    assert_eq!(&text[related.from..related.to], "callee");
    assert_eq!(tree.everything(), everything, "nothing was written");
}

#[test]
fn deleting_a_callee_whose_last_caller_is_edited_in_the_same_patch_is_one_change() {
    let tree = Tree::with("produced", TWO_FUNCTIONS);
    let caller = tree.id("caller");
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![
            json!({
                "item": caller,
                "expect": tree.digest("caller"),
                "replace": "body",
                "with": body("1"),
            }),
            json!({ "item": callee, "expect": tree.digest("callee"), "delete": null }),
        ],
    );

    assert!(outcome.applied(), "{:?}", outcome.rejections);
    let text = tree.read("a.warp");
    assert!(text.contains("fn caller() -> Int {\n    1\n}"), "{text}");
    assert!(!text.contains("fn callee"), "{text}");
}

#[test]
fn a_rename_keeps_the_id_and_moves_the_digest_the_revision_and_the_record() {
    let tree = Tree::with("rename", TWO_FUNCTIONS);
    let before = tree.package().revision();
    let callee = tree.id("callee");
    let digest = tree.digest("callee");

    let outcome = apply(
        &tree,
        vec![json!({ "item": callee, "expect": digest, "rename": "compute" })],
    );

    assert!(outcome.applied(), "{:?}", outcome.rejections);
    assert_ne!(outcome.revision, before, "a rename moves the revision");
    assert_eq!(tree.id("compute"), callee, "the item keeps its ID");
    assert_ne!(tree.digest("compute"), digest, "and its digest moves");
    assert!(tree.read("a.warp").contains("fn compute() -> Int"));
    let file = format!("{}.id", callee.trim_start_matches("w1:"));
    let record = tree
        .records()
        .into_iter()
        .find(|(name, _)| *name == file)
        .expect("the renamed item has a record");
    assert!(record.1.contains("\"name\":\"compute\""), "{}", record.1);
    assert!(
        record.1.contains("\"birth_name\":\"callee\""),
        "{}",
        record.1
    );
    assert!(record.1.contains("\"birth_module\":\"a\""), "{}", record.1);
}

#[test]
fn a_rename_to_a_name_the_module_already_has_is_refused() {
    let tree = Tree::with("taken", TWO_FUNCTIONS);
    let everything = tree.everything();
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![json!({ "item": callee, "expect": tree.digest("callee"), "rename": "caller" })],
    );

    assert_eq!(codes(&outcome), ["WARP-E0505"]);
    assert_eq!(tree.everything(), everything);
}

#[test]
fn an_edit_to_an_id_no_item_has_is_unknown_item() {
    let tree = Tree::with("unknown", TWO_FUNCTIONS);
    let everything = tree.everything();

    let outcome = apply(
        &tree,
        vec![json!({ "item": "w1:aaaaaaaaaaaaaaaaaaaaaaaaaa", "delete": null })],
    );

    assert_eq!(codes(&outcome), ["WARP-E0501"]);
    assert!(
        outcome.rejections[0].current.is_none(),
        "there is no item to show"
    );
    assert_eq!(tree.everything(), everything);
}

#[test]
fn an_append_adds_examples_to_the_end_of_the_item() {
    let tree = Tree::with("append", TWO_FUNCTIONS);
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![json!({
            "item": callee,
            "replace": "examples",
            "append": [example("zero")],
        })],
    );

    assert!(outcome.applied(), "{:?}", outcome.rejections);
    assert!(
        tree.read("a.warp").contains("example \"zero\" {\n    1\n}"),
        "{}",
        tree.read("a.warp")
    );
}

#[test]
fn a_subtree_that_is_not_the_shape_its_part_has_is_refused() {
    let tree = Tree::with("malformed", TWO_FUNCTIONS);
    let everything = tree.everything();
    let callee = tree.id("callee");

    let outcome = apply(
        &tree,
        vec![json!({
            "item": callee,
            "replace": "body",
            "with": { "kind": "nope" },
        })],
    );

    assert_eq!(codes(&outcome), ["WARP-E0504"]);
    assert_eq!(tree.everything(), everything);
}

#[test]
fn a_part_the_kind_does_not_have_is_not_replaceable() {
    let tree = Tree::with(
        "not-replaceable",
        "module a\n\nprimitive fn read(fd: Int) -> Bytes effect {io}\n",
    );
    let everything = tree.everything();
    let read = tree.id("read");

    let outcome = apply(
        &tree,
        vec![json!({
            "item": read,
            "replace": "body",
            "with": body("1"),
        })],
    );

    assert_eq!(codes(&outcome), ["WARP-E0503"]);
    assert_eq!(tree.everything(), everything);
}

#[test]
fn a_patch_with_no_edits_produces_the_revision_it_is_applied_to() {
    let tree = Tree::with("empty", TWO_FUNCTIONS);
    let revision = tree.package().revision();

    let outcome = apply(&tree, Vec::new());

    assert!(outcome.applied());
    assert_eq!(outcome.revision, revision);
    assert!(outcome.digests.is_empty());
}

#[test]
fn a_request_that_is_not_a_patch_is_not_read() {
    let request = |value: Value| patch::request(&value).expect_err("not a patch");

    assert!(
        request(json!({ "op": "check", "revision": "sha256:00", "edits": [] }))
            .0
            .contains("patch")
    );
    assert!(
        request(json!({ "revision": "sha256:00" }))
            .0
            .contains("edits")
    );
    assert!(
        request(json!({ "revision": "sha256:00", "edits": [{ "item": "w1:x", "delete": true }] }))
            .0
            .contains("null")
    );
    assert!(
        request(json!({
            "revision": "sha256:00",
            "edits": [{ "item": "w1:x", "delete": null, "expect": "sha256:0" , "with": {} }],
        }))
        .0
        .contains("one of")
    );
    assert!(
        request(json!({
            "revision": "sha256:00",
            "edits": [{ "item": "w1:x", "replace": "body", "with": {} , "also": 1 }],
        }))
        .0
        .contains("also")
    );
    assert!(
        request(json!({
            "revision": "sha256:00",
            "edits": [{ "new": { "kind": "fn" }, "in": "w1:x" }],
        }))
        .0
        .contains("new")
    );
}

#[test]
fn an_edit_still_applies_after_the_revision_it_was_computed_against_was_edited_elsewhere() {
    // §3: a patch is applied to the revision it finds, and a per-edit `expect`
    // is what refuses the stale one. Another item's edit moves the revision and
    // leaves this edit's target alone, so it applies.
    let tree = Tree::with("disjoint", TWO_FUNCTIONS);
    let before = tree.package().revision();
    let caller = tree.id("caller");

    let first = apply(
        &tree,
        vec![json!({
            "item": caller,
            "expect": tree.digest("caller"),
            "replace": "body",
            "with": body("0"),
        })],
    );
    assert!(first.applied(), "{:?}", first.rejections);

    let callee = tree.id("callee");
    let stale = request(
        &before,
        vec![json!({
            "item": callee,
            "expect": tree.digest("callee"),
            "rename": "compute",
        })],
    );
    let outcome =
        patch::apply(&tree.root, &patch::request(&stale).expect("reads")).expect("the patch runs");

    assert!(outcome.applied(), "{:?}", outcome.rejections);
}
