//! The decoder is the writer's inverse, over the corpus.
//!
//! [Decision 0007] makes a patch's subtree a canonical node, so the bytes a
//! client sends are the bytes whose hash is the digest an edit expects. That is
//! only true if reading a node back gives the tree it came from, for every node
//! the corpus contains — not for a handful of hand-written examples.
//!
//! Like the round-trip property, this needs a specification checkout:
//! `WARPBOOT_SPEC` points at one, and CI's corpus job sets it.
//!
//! [Decision 0007]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0007-a-patch-carries-canonical-subtrees.md

use std::fs;
use std::path::{Path, PathBuf};

use warpboot::{canonical, decode, parser};

fn spec_root() -> Option<PathBuf> {
    let root = std::env::var_os("WARPBOOT_SPEC").map(PathBuf::from)?;
    let root = root.canonicalize().unwrap_or(root);
    assert!(
        root.join("examples").is_dir() && root.join("tests").is_dir(),
        "{} is not a `warp` checkout: it has no `examples/` and `tests/`",
        root.display()
    );
    Some(root)
}

fn warp_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            warp_files(&path, files);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "warp")
        {
            files.push(path);
        }
    }
}

#[test]
fn every_item_in_the_corpus_decodes_to_itself() {
    let Some(root) = spec_root() else {
        eprintln!("WARPBOOT_SPEC is unset, so there is no corpus here to decode");
        return;
    };

    let mut files = Vec::new();
    for corpus in ["examples", "tests"] {
        warp_files(&root.join(corpus), &mut files);
    }
    files.sort();

    let mut decoded = 0;
    for path in files {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(source) = String::from_utf8(bytes) else {
            continue;
        };

        let (tree, _) = parser::parse_text("a.warp", &source);
        for item in &tree.items {
            let bytes = canonical::item(item);
            let value: serde_json::Value = serde_json::from_str(&bytes).unwrap_or_else(|error| {
                panic!("{}: canonical bytes are not JSON: {error}", path.display())
            });

            let back = decode::item(&value).unwrap_or_else(|failure| {
                panic!(
                    "{}: {} is not the shape the writer emitted: {}",
                    path.display(),
                    failure.code,
                    failure.message
                )
            });

            assert_eq!(
                back,
                *item,
                "{}: an item did not survive its own canonical bytes",
                path.display()
            );
            assert_eq!(
                canonical::item(&back),
                bytes,
                "{}: decoding then writing moved the bytes",
                path.display()
            );
            decoded += 1;
        }
    }

    assert!(
        decoded >= 40,
        "the corpus should hold at least forty items to decode; saw {decoded}"
    );
}
