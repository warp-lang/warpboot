//! The patch operation's tests: one edit, one refusal, one resend at a time.

use super::*;
use crate::contract;
use crate::decode;
use crate::package::Package;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// A throwaway package with one module.
struct Tree {
    root: std::path::PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("warpboot-patch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        Self { root }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("a file has a directory"))
            .expect("the directory is writable");
        fs::write(path, contents).expect("the file is writable");
    }

    fn apply(&self, seen: &mut Seen, request: Value) -> Value {
        apply(&self.root, &request, seen).expect("the request is readable")
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const SOURCE: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";

fn package(name: &str) -> Tree {
    let tree = Tree::new(name);
    tree.write("a.warp", SOURCE);
    tree
}

fn item_named(root: &Path, name: &str) -> crate::package::Assigned {
    let package = Package::read(root).expect("the package reads");
    package
        .modules()
        .iter()
        .flat_map(|module| &module.items)
        .find(|item| item.item.name() == name)
        .cloned()
        .expect("the item exists")
}

fn revision_of(root: &Path) -> String {
    Package::read(root).expect("the package reads").revision()
}

fn body(value: u64) -> Value {
    json!({
        "statements": [],
        "value": { "kind": "int", "value": value },
        "value_remark": null,
        "remark": null,
    })
}

fn request(request_id: &str, edits: Value) -> Value {
    json!({
        "op": "patch",
        "contract": contract::CONTRACT,
        "request_id": request_id,
        "revision": "sha256:whatever-the-client-saw",
        "edits": edits,
    })
}

#[test]
fn an_edit_replaces_a_part_and_the_revision_moves() {
    let tree = package("revision");
    let before = revision_of(&tree.root);
    let one = item_named(&tree.root, "one").id;

    let response = tree.apply(
        &mut Seen::new(),
        request(
            "r1",
            json!([{ "item": one, "replace": "body", "with": body(11) }]),
        ),
    );

    assert_eq!(response["edits"][0]["item"], one);
    assert!(
        response["edits"][0]["digest"]
            .as_str()
            .is_some_and(|digest| digest.starts_with("sha256:")),
        "{response}"
    );
    assert_ne!(response["revision"], before);
    assert!(response.get("rejected").is_none(), "{response}");
}

#[test]
fn a_stale_expectation_refuses_the_whole_patch() {
    let tree = package("stale");
    let before = revision_of(&tree.root);
    let one = item_named(&tree.root, "one").id;
    let two = item_named(&tree.root, "two").id;

    let response = tree.apply(
            &mut Seen::new(),
            request(
                "r2",
                json!([
                    { "item": one, "replace": "body", "with": body(11) },
                    { "item": two, "expect": "sha256:not-the-digest", "replace": "body", "with": body(22) }
                ]),
            ),
        );

    assert_eq!(response["revision"], before, "nothing was applied");
    assert_eq!(response["edits"], json!([]));

    let rejected = &response["rejected"][0];
    assert_eq!(rejected["edit"], 1);
    assert_eq!(rejected["code"], EXPECTATION_MISMATCH);
    assert_eq!(rejected["message"]["template"], "expectation-mismatch");
    assert_eq!(
        rejected["current"]["name"], "two",
        "a rejection carries the item as it is"
    );
}

#[test]
fn an_edit_whose_expectation_holds_is_applied() {
    let tree = package("expect");
    let one = item_named(&tree.root, "one");

    let response = tree.apply(
        &mut Seen::new(),
        request(
            "r3",
            json!([{ "item": one.id, "expect": one.digest, "replace": "body", "with": body(7) }]),
        ),
    );

    assert!(response.get("rejected").is_none(), "{response}");
}

#[test]
fn an_unknown_item_is_refused() {
    let tree = package("unknown");
    let response = tree.apply(
            &mut Seen::new(),
            request(
                "r4",
                json!([{ "item": "w1:00000000000000000000000000", "replace": "body", "with": body(1) }]),
            ),
        );

    let rejected = &response["rejected"][0];
    assert_eq!(rejected["code"], UNKNOWN_ITEM);
    assert_eq!(rejected["message"]["template"], "unknown-item");
    assert_eq!(rejected["current"], Value::Null);
}

#[test]
fn a_new_item_gets_an_id_and_a_name_in_use_is_refused() {
    let tree = package("new");
    let before = revision_of(&tree.root);

    let added = json!({
        "kind": "fn",
        "public": false,
        "name": "three",
        "type_params": [],
        "params": [],
        "returns": { "kind": "prim", "name": "Int" },
        "effects": [],
        "requires": null,
        "ensures": null,
        "body": { "statements": [], "value": { "kind": "int", "value": 3 }, "value_remark": null, "remark": null },
        "examples": [],
        "doc": [],
        "remark": null,
    });

    let response = tree.apply(
        &mut Seen::new(),
        request("r5", json!([{ "new": added, "in": "a" }])),
    );

    assert!(response.get("rejected").is_none(), "{response}");
    assert!(
        response["edits"][0]["item"]
            .as_str()
            .is_some_and(|id| id.starts_with("w1:")),
        "{response}"
    );
    assert_ne!(response["revision"], before);

    let mut taken = added.clone();
    taken["name"] = Value::String("one".to_owned());
    let refused = tree.apply(
        &mut Seen::new(),
        request("r6", json!([{ "new": taken, "in": "a" }])),
    );
    assert_eq!(refused["rejected"][0]["code"], "WARP-E0505");
    assert_eq!(refused["rejected"][0]["message"]["params"]["name"], "one");
}

#[test]
fn a_part_the_kind_does_not_have_is_refused_and_a_bad_node_is_refused() {
    let tree = Tree::new("primitive");
    tree.write(
        "a.warp",
        "module a\n\npub primitive fn read(fd: Int) -> Bytes effect {io}\n",
    );
    let read = item_named(&tree.root, "read").id;

    let body_rejected = tree.apply(
        &mut Seen::new(),
        request(
            "r7",
            json!([{ "item": read.clone(), "replace": "body", "with": body(1) }]),
        ),
    );
    assert_eq!(
        body_rejected["rejected"][0]["code"],
        decode::NOT_REPLACEABLE
    );
    assert_eq!(
        body_rejected["rejected"][0]["message"]["template"],
        "not-replaceable"
    );

    let shape_rejected = tree.apply(
        &mut Seen::new(),
        request(
            "r8",
            json!([{ "item": read, "replace": "docs", "with": { "colour": "red" } }]),
        ),
    );
    assert_eq!(shape_rejected["rejected"][0]["code"], decode::MALFORMED);
}

#[test]
fn the_same_request_id_applies_nothing_twice() {
    let tree = package("resent");
    let one = item_named(&tree.root, "one").id;
    let mut seen = Seen::new();

    let first = tree.apply(
        &mut seen,
        request(
            "r9",
            json!([{ "item": one.clone(), "replace": "body", "with": body(5) }]),
        ),
    );
    let second = tree.apply(
        &mut seen,
        request(
            "r9",
            json!([{ "item": one, "replace": "body", "with": body(5) }]),
        ),
    );

    assert_eq!(first, second, "a resend returns the first answer");
    assert_eq!(seen.len(), 1);
}

#[test]
fn a_request_without_edits_is_not_a_patch() {
    let tree = package("noedits");
    let mut seen = Seen::new();

    assert!(apply(&tree.root, &json!({ "request_id": "r10" }), &mut seen).is_err());
    assert!(apply(&tree.root, &json!({ "edits": [] }), &mut seen).is_err());
}
