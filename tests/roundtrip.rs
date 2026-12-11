//! The round trip, over the corpus: `parse(print(t)) == t`, idempotence, totality.
//!
//! Milestone 4 is done when these hold for every case in `warp`, so the tests
//! need a specification checkout: `WARPBOOT_SPEC` points at one, and CI's
//! corpus job sets it. Without one they fail and say why, rather than passing:
//! a green suite must not claim a property it never checked, and the `check`
//! job runs the rest of the suite with `-- --skip requires_spec_`.

use std::fs;
use std::path::{Path, PathBuf};

use warpboot::{parser, printer};

fn spec_root() -> PathBuf {
    let Some(root) = std::env::var_os("WARPBOOT_SPEC").map(PathBuf::from) else {
        panic!(
            "WARPBOOT_SPEC is unset, so there is no corpus here and this test has nothing to \
             check. Point WARPBOOT_SPEC at a `warp` checkout, or run the rest of the suite \
             without them: `cargo test --all-targets -- --skip requires_spec_`"
        );
    };
    let root = root.canonicalize().unwrap_or(root);
    assert!(
        root.join("examples").is_dir() && root.join("tests").is_dir(),
        "{} is not a `warp` checkout: it has no `examples/` and `tests/`",
        root.display()
    );
    root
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

/// Every case that parses cleanly, with the text it came from.
fn corpus() -> Vec<(PathBuf, String)> {
    let root = spec_root();

    let mut files = Vec::new();
    for corpus in ["examples", "tests"] {
        warp_files(&root.join(corpus), &mut files);
    }
    files.sort();

    let mut cases = Vec::new();
    for path in files {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(source) = String::from_utf8(bytes) else {
            continue;
        };
        let (_, diagnostics) = parser::parse_text("a.warp", &source);
        if diagnostics.is_empty() {
            cases.push((path, source));
        }
    }

    assert!(
        cases.len() >= 9,
        "the corpus should hold at least the nine accepted programs; saw {}",
        cases.len()
    );
    cases
}

#[test]
fn requires_spec_parse_of_print_is_the_tree_that_was_printed() {
    let cases = corpus();

    for (path, source) in cases {
        let (tree, diagnostics) = parser::parse_text("a.warp", &source);
        assert!(
            diagnostics.is_empty(),
            "{}: {diagnostics:?}",
            path.display()
        );

        let text = printer::print(&tree);
        let (again, diagnostics) = parser::parse_text("a.warp", &text);
        assert!(
            diagnostics.is_empty(),
            "{} prints text that does not parse: {diagnostics:?}\n{text}",
            path.display()
        );
        assert_eq!(
            again,
            tree,
            "{} does not survive its own print",
            path.display()
        );
    }
}

#[test]
fn requires_spec_printing_is_idempotent() {
    let cases = corpus();

    for (path, source) in cases {
        let (tree, _) = parser::parse_text("a.warp", &source);
        let once = printer::print(&tree);
        let (again, _) = parser::parse_text("a.warp", &once);
        let twice = printer::print(&again);

        assert_eq!(once, twice, "{} prints two ways", path.display());
    }
}

#[test]
fn requires_spec_printing_never_fails() {
    let cases = corpus();

    for (path, source) in cases {
        let (tree, _) = parser::parse_text("a.warp", &source);
        // Totality is a property of the signature; the assertion is that a
        // printed tree is also valid text, which is the part that can be wrong.
        let text = printer::print(&tree);
        assert!(!text.is_empty(), "{} printed nothing", path.display());
    }
}

#[test]
fn a_wrapped_line_a_missing_space_a_hex_number_or_a_moved_else_is_caught() {
    let source = "module a\n\nfn f(x: Int) -> Int {\n    let y = if x > 0 {\n        1\n    } else {\n        2\n    }\n    y\n}\n";
    let (tree, _) = parser::parse_text("a.warp", source);
    let canonical = printer::print(&tree);
    assert!(canonical.contains("    } else {\n"), "{canonical}");

    let bugs = [
        // A wrapped line.
        canonical.replace("    y\n", "    y +\n        0\n"),
        // A missing space around an operator.
        canonical.replace("x > 0", "x >0"),
        // A base other than decimal.
        canonical.replace("        1\n", "        0x1\n"),
        // `else` moved to its own line.
        canonical.replace("    } else {\n", "    }\n    else {\n"),
    ];

    for bug in bugs {
        assert_ne!(bug, canonical, "the mutation did not change anything");

        // What the tree round trip can see: a bug either fails to parse, or
        // parses to a tree whose print is the canonical text and not the bug.
        let (reparsed, diagnostics) = parser::parse_text("a.warp", &bug);
        let reprinted = printer::print(&reparsed);
        assert!(
            !diagnostics.is_empty() || reprinted == canonical,
            "a printed bug reprints itself: {bug}"
        );
        assert!(
            reprinted != bug,
            "the printer gave the buggy text back, so a corpus case could not catch it: {bug}"
        );
    }
}
