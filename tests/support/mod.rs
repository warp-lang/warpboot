//! The trees a merge check is asked about, built as text and through real git.
//!
//! Shared by the scenario tests and the git tests, which are two test crates.

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use warpboot::merge_check::{Answer, Request};

/// The package name every tree declares, so all four name one package.
pub const MANIFEST: &str = "name = \"merged\"\n";

/// A directory of Warp source, and the way to write one.
pub struct Tree {
    pub root: PathBuf,
}

impl Tree {
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "warpboot-merge-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        let tree = Self { root };
        tree.write("warp.toml", MANIFEST);
        tree
    }

    pub fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the directory is writable");
        }
        fs::write(path, contents).expect("the file is writable");
    }

    pub fn path(&self) -> &str {
        self.root.to_str().expect("a UTF-8 temp path")
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Four trees, each holding the same one file when its text is not empty.
pub fn four(
    name: &str,
    common: &str,
    ours: &str,
    theirs: &str,
    merged: &str,
) -> (Tree, Tree, Tree, Tree) {
    let trees = [
        Tree::new(&format!("{name}-common")),
        Tree::new(&format!("{name}-ours")),
        Tree::new(&format!("{name}-theirs")),
        Tree::new(&format!("{name}-merge")),
    ];
    for (tree, text) in trees.iter().zip([common, ours, theirs, merged]) {
        if !text.is_empty() {
            tree.write("a.warp", text);
        }
    }
    let [common, ours, theirs, merge] = trees;
    (common, ours, theirs, merge)
}

/// The request four trees make.
pub fn build(common: &Tree, ours: &Tree, theirs: &Tree, merge: Option<&Tree>) -> Request {
    Request {
        common: common.root.clone(),
        ours: ours.root.clone(),
        theirs: theirs.root.clone(),
        merge: merge.map(|tree| tree.root.clone()),
    }
}

/// The codes an answer's findings carry, in order.
pub fn codes(answer: &Answer) -> Vec<&'static str> {
    answer
        .diagnostics
        .iter()
        .map(|finding| finding.code)
        .collect()
}

/// The items an answer's findings name, in order.
pub fn items(answer: &Answer) -> Vec<&str> {
    answer
        .diagnostics
        .iter()
        .map(|finding| finding.item.as_str())
        .collect()
}

/// Runs the `warpboot` binary.
pub fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_warpboot"))
        .args(args)
        .output()
        .expect("warpboot runs")
}

/// What a run printed.
pub fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("UTF-8")
}

/// A real `git merge` of two branches, checked out as the four trees.
pub struct Merge {
    root: PathBuf,
    pub common: PathBuf,
    pub ours: PathBuf,
    pub theirs: PathBuf,
    pub merged: PathBuf,
}

impl Merge {
    /// Merges a branch into `main`, both from `common`, and checks out four trees.
    ///
    /// `file` is where the text lives, relative to the package root; the three
    /// texts must declare the module it derives ([files.md] §2).
    ///
    /// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
    pub fn build(name: &str, file: &str, common: &str, ours: &str, theirs: &str) -> Self {
        let root = Tree::new(name).root.join("repo");
        fs::create_dir_all(&root).expect("the repo root is writable");

        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&root)
                .output()
                .expect("git runs");
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).expect("UTF-8")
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
                "--allow-empty",
            ]);
        };
        let rev = |what: &str| git(&["rev-parse", what]).trim().to_owned();
        let write = |text: &str| {
            fs::write(root.join(file), text).expect("the file is writable");
        };

        fs::write(root.join("warp.toml"), MANIFEST).expect("the manifest is writable");
        write(common);
        git(&["init", "-q", "-b", "main"]);
        commit("common");
        let common_sha = rev("HEAD");

        git(&["checkout", "-qb", "theirs"]);
        write(theirs);
        commit("theirs");
        let theirs_sha = rev("HEAD");

        git(&["checkout", "-q", "main"]);
        write(ours);
        commit("ours");
        let ours_sha = rev("HEAD");

        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "merge",
            "--no-edit",
            "-q",
            "theirs",
        ]);
        let merged_sha = rev("HEAD");

        let parent = root.parent().expect("the repo has a parent").to_path_buf();
        let tree = |name: &str, sha: &str| {
            let path = parent.join(name);
            git(&[
                "worktree",
                "add",
                "-q",
                "--detach",
                path.to_str().expect("a path"),
                sha,
            ]);
            path
        };

        let common = tree("common", &common_sha);
        let ours = tree("ours", &ours_sha);
        let theirs = tree("theirs", &theirs_sha);
        let merged = tree("merged", &merged_sha);
        Self {
            root,
            common,
            ours,
            theirs,
            merged,
        }
    }

    /// The question these four trees answer.
    pub fn request(&self) -> Request {
        Request {
            common: self.common.clone(),
            ours: self.ours.clone(),
            theirs: self.theirs.clone(),
            merge: Some(self.merged.clone()),
        }
    }
}

impl Drop for Merge {
    fn drop(&mut self) {
        let _ = Command::new("git")
            .args(["worktree", "prune"])
            .current_dir(&self.root)
            .output();
        if let Some(parent) = self.root.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}
