//! Milestone 5's rename-in-one-branch exit criterion, asserted over a real merge.
//!
//! [roadmap.md] asks that a rename in one branch and an edit in another merge
//! keeps one ID, "read from the committed records rather than re-derived". That
//! is a property of the toolchain and of git together, so it is built the way a
//! client builds it: a package on disk, `patch::apply` in each branch, a real
//! `git merge`, and `Package::read` on the result.
//!
//! The clone criterion is `tests/records.rs`'s `a_clone_reproduces_every_id_from_the_records`,
//! which was written first and checks more: it moves an item between modules and
//! reads every ID back from the copy.
//!
//! [roadmap.md]: https://github.com/warp-lang/warp/blob/main/docs/roadmap.md

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use warpboot::{contract, package::Package, patch};

/// The package name the test declares.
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
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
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
