//! Two of milestone 5's exit criteria, each asserted where it can fail.
//!
//! [roadmap.md] asks for two behaviours that no test in this repository checked:
//! that every ID survives a package being deleted and cloned, and that a rename
//! in one branch and an edit in another merge into one item with one ID. Both
//! are properties of the toolchain rather than of a function, so both are built
//! the way a client builds them — a package on disk, `patch::apply`, and, for
//! the second, a real `git merge`.
//!
//! [roadmap.md]: https://github.com/warp-lang/warp/blob/main/docs/roadmap.md

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use warpboot::{contract, package::Package, patch};

/// The package name both tests declare.
const MANIFEST: &str = "name = \"criteria\"\n";

/// Two functions, so an edit can land on one while a rename lands on the other.
const SOURCE: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";

/// A throwaway directory.
struct Dir {
    root: PathBuf,
}

impl Dir {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "warpboot-criteria-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        Self { root }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the directory is writable");
        }
        fs::write(path, contents).expect("the file is writable");
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Every record file a package holds, by name, as it stands.
fn records(root: &Path) -> Vec<(String, String)> {
    let Ok(entries) = fs::read_dir(root.join("ids")) else {
        return Vec::new();
    };

    let mut records: Vec<(String, String)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "id"))
        .map(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = fs::read_to_string(&path).expect("a record is readable");
            (name, text)
        })
        .collect();
    records.sort();
    records
}

fn revision(root: &Path) -> String {
    Package::read(root).expect("the package reads").revision()
}

/// The ID and digest of the item the package calls `name`.
fn item_named(root: &Path, name: &str) -> (String, String) {
    let package = Package::read(root).expect("the package reads");
    package
        .modules()
        .iter()
        .flat_map(|module| &module.items)
        .find(|assigned| assigned.item.name() == name)
        .map(|assigned| (assigned.id.clone(), assigned.digest.clone()))
        .unwrap_or_else(|| panic!("no item is named {name}"))
}

/// Applies one patch, which must be accepted.
fn apply(root: &Path, request_id: &str, edits: Value) {
    let value = json!({
        "op": "patch",
        "contract": contract::CONTRACT,
        "request_id": request_id,
        "revision": revision(root),
        "edits": edits,
    });

    let request = patch::request(&value).unwrap_or_else(|why| panic!("{why}"));
    let outcome = patch::apply(root, &request).expect("the patch runs");
    assert!(
        outcome.applied(),
        "{request_id} was refused: {:?}",
        outcome.rejections
    );
}

/// Copies every file under `from` into `to`.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the copy is writable");
    for entry in fs::read_dir(from)
        .expect("the source reads")
        .filter_map(Result::ok)
    {
        let source = entry.path();
        let target = to.join(entry.file_name());
        if source.is_dir() {
            copy(&source, &target);
        } else {
            fs::copy(&source, &target).expect("the file copies");
        }
    }
}

#[test]
fn every_id_is_the_same_after_the_package_is_deleted_and_cloned() {
    let package = Dir::new("reclone");
    package.write("warp.toml", MANIFEST);
    package.write("a.warp", SOURCE);

    let renamed = item_named(&package.root, "one").0;
    apply(
        &package.root,
        "rename",
        json!([{ "item": renamed.clone(), "rename": "uno" }]),
    );

    let before = records(&package.root);
    let before_revision = revision(&package.root);
    assert_eq!(before.len(), 1, "the rename registered one: {before:?}");
    let (_, record) = &before[0];
    assert!(
        record.contains("\"name\":\"uno\"") && record.contains("\"birth_name\":\"one\""),
        "the record carries the new name and the birth: {record}"
    );

    let clone = Dir::new("reclone-copy");
    copy(&package.root, &clone.root);
    fs::remove_dir_all(&package.root).expect("the workspace is deleted");

    assert_eq!(
        records(&clone.root),
        before,
        "a record is a file, not a cache: a clone has the bytes it had"
    );
    assert_eq!(
        revision(&clone.root),
        before_revision,
        "and the state it names is the same state"
    );
    assert_eq!(
        item_named(&clone.root, "uno").0,
        renamed,
        "an ID comes from the record, not from the path the package sits on"
    );
}

#[test]
fn a_rename_in_one_branch_and_an_edit_in_another_keep_one_id() {
    let dir = Dir::new("branches");
    let root = dir.root.join("repo");
    fs::create_dir_all(&root).expect("the repo root is writable");

    let git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    let commit = |message: &str| {
        git(&["add", "-A"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            message,
        ]);
    };

    fs::write(root.join("warp.toml"), MANIFEST).expect("the manifest is writable");
    fs::write(root.join("a.warp"), SOURCE).expect("the file is writable");
    git(&["init", "-q", "-b", "main"]);
    commit("common");

    let renamed = item_named(&root, "one").0;
    let edited = item_named(&root, "two").0;

    git(&["checkout", "-qb", "theirs"]);
    let body = json!({
        "statements": [],
        "value": { "kind": "int", "value": 22 },
        "value_remark": null,
        "remark": null,
    });
    apply(
        &root,
        "edit",
        json!([{ "item": edited.clone(), "replace": "body", "with": body }]),
    );
    commit("an edit in theirs");

    git(&["checkout", "-q", "main"]);
    apply(
        &root,
        "rename",
        json!([{ "item": renamed.clone(), "rename": "uno" }]),
    );
    commit("a rename in ours");

    // A merge is a commit, so it needs an author, and CI has no global one.
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "merge",
        "-q",
        "--no-edit",
        "theirs",
    ]);

    assert_eq!(
        item_named(&root, "uno").0,
        renamed,
        "the merged tree keeps the renamed item's ID"
    );
    assert_eq!(item_named(&root, "two").0, edited, "and the edited item's");
}
