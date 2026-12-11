//! The corpus, truncated at every token boundary: the parser returns, never panics.
//!
//! Milestone 3's exit criterion is a property over the cases in `warp`, so these
//! tests need a specification checkout. `WARPBOOT_SPEC` points at one — CI's
//! corpus job sets it — and without one they fail and say why, rather than
//! passing: a green suite must not claim a property it never checked, and the
//! `check` job runs the rest of the suite with `-- --skip requires_spec_`.

use std::fs;
use std::path::{Path, PathBuf};

use warpboot::{lexer, parser};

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

#[test]
fn requires_spec_every_file_survives_a_truncated_token_stream() {
    let root = spec_root();

    let mut files = Vec::new();
    for corpus in ["examples", "tests"] {
        warp_files(&root.join(corpus), &mut files);
    }
    files.sort();

    let mut checked = 0;
    for path in &files {
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        checked += 1;

        let Ok(source) = std::str::from_utf8(&bytes) else {
            // A case may be a file that is not text at all; it has no tokens.
            continue;
        };
        let (tokens, _) = lexer::lex("a.warp", source);

        for length in 0..=tokens.len() {
            // The claim is only that nothing here panics: any prefix of a token
            // stream is a file a client could send.
            let _ = parser::parse("a.warp", source, &tokens[..length]);
        }
    }

    assert!(
        checked >= 14,
        "the corpus should hold at least the fourteen cases it started with; saw {checked}"
    );
}

#[test]
fn requires_spec_every_example_parses_without_a_diagnostic() {
    let root = spec_root();

    let mut examples = Vec::new();
    warp_files(&root.join("examples"), &mut examples);
    examples.sort();
    assert!(!examples.is_empty(), "`examples/` is empty");

    for path in &examples {
        let source = fs::read_to_string(path).expect("an example is text");
        let (tokens, lexical) = lexer::lex("a.warp", &source);
        assert!(lexical.is_empty(), "{}: {lexical:?}", path.display());

        let (_, diagnostics) = parser::parse("a.warp", &source, &tokens);
        assert!(
            diagnostics.is_empty(),
            "{}: {diagnostics:?}",
            path.display()
        );
    }
}
