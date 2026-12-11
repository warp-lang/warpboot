//! A resent patch returns the revision the first one produced.
//!
//! Contract §3: "A patch is idempotent under the same `request_id`: a resent patch
//! returns the same result and applies nothing twice." The cases here are what a
//! client retrying after a dropped response observes — one edit, one revision.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use warpboot::package::Package;
use warpboot::patch::{self, Session};

const TWO_FUNCTIONS: &str =
    "module a\n\nfn caller() -> Int {\n    callee()\n}\n\nfn callee() -> Int {\n    1\n}\n";

/// A throwaway package under the system temp directory.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("warpboot-resend-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        fs::write(root.join("warp.toml"), "name = \"header\"\n").expect("the manifest writes");
        fs::write(root.join("a.warp"), TWO_FUNCTIONS).expect("the module writes");
        Self { root }
    }

    fn package(&self) -> Package {
        Package::read(&self.root).expect("the package reads")
    }

    fn id(&self, name: &str) -> String {
        self.package()
            .modules()
            .iter()
            .flat_map(|module| module.items.iter())
            .find(|item| item.item.name() == name)
            .unwrap_or_else(|| panic!("no item is named {name}"))
            .id
            .clone()
    }

    fn digest(&self, name: &str) -> String {
        self.package()
            .modules()
            .iter()
            .flat_map(|module| module.items.iter())
            .find(|item| item.item.name() == name)
            .unwrap_or_else(|| panic!("no item is named {name}"))
            .digest
            .clone()
    }

    fn source(&self) -> String {
        fs::read_to_string(self.root.join("a.warp")).expect("the module reads")
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The canonical node of an `example`, taken from an item that has one.
fn example(name: &str) -> Value {
    let (file, diagnostics) = warpboot::parser::parse_text(
        "a.warp",
        &format!(
            "module a\n\nfn made() -> Int {{\n    1\n}}\n\nexample \"{name}\" {{\n    1\n}}\n"
        ),
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let bytes: Value =
        serde_json::from_str(&warpboot::canonical::item(&file.items[0])).expect("JSON");
    bytes["examples"][0].clone()
}

/// The request object §4 gives for `edits`, under `request_id`.
fn request(request_id: &str, revision: &str, edits: Vec<Value>) -> Value {
    json!({
        "op": "patch",
        "contract": "3.0.0",
        "request_id": request_id,
        "revision": revision,
        "edits": edits,
    })
}

fn read(value: &Value) -> patch::Request {
    patch::request(value).expect("the request reads")
}

#[test]
fn a_resent_patch_returns_the_first_revision_and_applies_nothing() {
    let tree = Tree::new("same");
    let mut session = Session::new();
    let callee = tree.id("callee");

    let patch = request(
        "a3f1c2d0",
        &tree.package().revision(),
        vec![json!({
            "item": callee,
            "expect": tree.digest("callee"),
            "replace": "examples",
            "append": [example("first")],
        })],
    );

    let first = session
        .apply(&tree.root, &read(&patch))
        .expect("the first patch runs");
    let after_first = tree.source();
    let digest = tree.digest("callee");

    let second = session
        .apply(&tree.root, &read(&patch))
        .expect("the resend is answered");

    assert_eq!(second, first, "the same answer, digests and all");
    assert_eq!(
        tree.source(),
        after_first,
        "the example was not appended twice"
    );
    assert_eq!(tree.digest("callee"), digest, "the item did not move");
    assert_eq!(tree.package().revision(), first.revision);
    assert_eq!(session.answered(), 1, "one patch, one answer");
}

#[test]
fn a_resend_after_another_patch_returns_the_revision_it_produced() {
    let tree = Tree::new("later");
    let mut session = Session::new();
    let caller = tree.id("caller");
    let callee = tree.id("callee");

    let first_patch = request(
        "first",
        &tree.package().revision(),
        vec![json!({
            "item": callee,
            "expect": tree.digest("callee"),
            "replace": "examples",
            "append": [example("first")],
        })],
    );
    let first = session
        .apply(&tree.root, &read(&first_patch))
        .expect("the first patch runs");

    let second_patch = request(
        "second",
        &tree.package().revision(),
        vec![json!({
            "item": caller,
            "expect": tree.digest("caller"),
            "rename": "entry",
        })],
    );
    let second = session
        .apply(&tree.root, &read(&second_patch))
        .expect("the second patch runs");
    assert_ne!(second.revision, first.revision);

    let resent = session
        .apply(&tree.root, &read(&first_patch))
        .expect("the resend is answered");

    assert_eq!(resent, first, "the answer the first response carried");
    assert_eq!(
        tree.package().revision(),
        second.revision,
        "the package is where the last accepted patch left it"
    );
}

#[test]
fn a_refused_patch_is_resent_as_the_same_refusal() {
    let tree = Tree::new("refused");
    let mut session = Session::new();
    let callee = tree.id("callee");

    let patch = request(
        "a3f1c2d0",
        &tree.package().revision(),
        vec![json!({ "item": callee, "expect": "sha256:00", "delete": null })],
    );

    let first = session
        .apply(&tree.root, &read(&patch))
        .expect("a refusal is an answer");
    assert_eq!(first.rejections.len(), 1);
    let second = session
        .apply(&tree.root, &read(&patch))
        .expect("the resend is answered");

    assert_eq!(second, first);
    assert_eq!(tree.package().revision(), read(&patch).revision);
}

#[test]
fn a_different_patch_under_an_answered_request_id_is_refused() {
    let tree = Tree::new("reused");
    let mut session = Session::new();
    let callee = tree.id("callee");
    let caller = tree.id("caller");

    let first_patch = request(
        "a3f1c2d0",
        &tree.package().revision(),
        vec![json!({ "item": callee, "expect": tree.digest("callee"), "delete": null })],
    );
    session
        .apply(&tree.root, &read(&first_patch))
        .expect("the first patch runs");

    let other = request(
        "a3f1c2d0",
        &tree.package().revision(),
        vec![json!({ "item": caller, "expect": tree.digest("caller"), "rename": "entry" })],
    );
    let refused = session
        .apply(&tree.root, &read(&other))
        .expect_err("a different patch under a used ID is refused");

    assert!(refused.to_string().contains("warp#143"), "{refused}");
    assert_eq!(
        tree.package().revision()[..],
        session
            .apply(&tree.root, &read(&first_patch))
            .expect("the first patch is still the answer")
            .revision[..],
        "nothing applied"
    );
}

#[test]
fn a_patch_without_a_request_id_is_applied_whenever_it_arrives() {
    let tree = Tree::new("unkeyed");
    let mut session = Session::new();
    let callee = tree.id("callee");

    let mut patch = request(
        "unused",
        &tree.package().revision(),
        vec![json!({
            "item": callee,
            "replace": "examples",
            "append": [example("first")],
        })],
    );
    patch
        .as_object_mut()
        .expect("an object")
        .remove("request_id");

    session
        .apply(&tree.root, &read(&patch))
        .expect("the first patch runs");
    let first = tree.source();
    session
        .apply(&tree.root, &read(&patch))
        .expect("the second patch runs");

    assert_ne!(tree.source(), first, "an unkeyed patch has no identity");
    assert_eq!(session.answered(), 0);
}
