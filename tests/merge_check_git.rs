//! `merge-check` on merges `git` actually made.
//!
//! The scenario tests write the three-way merge by hand, which asserts rather
//! than tests the claim that `git merge` accepts the text. These build the merge
//! with git, check out its two parents and their merge base, and ask the same
//! question of the result — milestone 5's exit criterion is the first test here.

mod support;

use std::fs;
use std::path::PathBuf;
use support::{Merge, codes, items};
use warpboot::merge_check;

const ONE_AND_TWO: &str =
    "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";

const ONE_EDITED: &str =
    "module a\n\nfn one() -> Int {\n    10\n}\n\nfn two() -> Int {\n    2\n}\n";

const TWO_EDITED: &str =
    "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    20\n}\n";

const PAIR: &str = "module a\n\nfn pair() -> Int {\n    let a = 1\n    let b = 2\n    let c = 3\n    let d = 4\n    let e = 5\n    let f = 6\n    let g = 7\n    let h = 8\n    a + b + c + d + e + f + g + h\n}\n";

const PAIR_OURS: &str = "module a\n\nfn pair() -> Int {\n    let a = 10\n    let b = 2\n    let c = 3\n    let d = 4\n    let e = 5\n    let f = 6\n    let g = 7\n    let h = 8\n    a + b + c + d + e + f + g + h\n}\n";

const PAIR_THEIRS: &str = "module a\n\nfn pair() -> Int {\n    let a = 1\n    let b = 2\n    let c = 3\n    let d = 4\n    let e = 5\n    let f = 6\n    let g = 7\n    let h = 80\n    a + b + c + d + e + f + g + h\n}\n";

const ONE: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn y() -> Int {\n    2\n}\n\nfn z() -> Int {\n    3\n}\n";

const ONE_AND_HELPER_A: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn y() -> Int {\n    2\n}\n\nfn z() -> Int {\n    3\n}\n\nfn helper() -> Int {\n    4\n}\n";

const ONE_AND_HELPER_B: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn helper() -> Int {\n    5\n}\n\nfn y() -> Int {\n    2\n}\n\nfn z() -> Int {\n    3\n}\n";

/// Milestone 5's exit criterion: git accepts the text, the check refuses it.
#[test]
fn git_accepts_two_edits_to_one_item_and_the_check_refuses_it() {
    let merged = Merge::build("git-one-item", "a.warp", PAIR, PAIR_OURS, PAIR_THEIRS);

    let answer = merge_check::check(&merged.request());

    assert_eq!(answer.status, merge_check::ERRORS, "{:?}", answer.to_json());
    assert_eq!(codes(&answer), ["WARP-E0502"]);
    assert!(items(&answer)[0].starts_with("w1:"));
}

#[test]
fn git_merges_two_births_of_one_name_and_the_check_refuses_it() {
    let merged = Merge::build(
        "git-two-births",
        "a.warp",
        ONE,
        ONE_AND_HELPER_A,
        ONE_AND_HELPER_B,
    );

    let answer = merge_check::check(&merged.request());

    assert_eq!(answer.status, merge_check::ERRORS);
    assert_eq!(codes(&answer), ["WARP-E0505"], "{:?}", answer.diagnostics);
}

#[test]
fn a_real_merge_of_disjoint_items_passes() {
    let merged = Merge::build(
        "git-disjoint",
        "a.warp",
        ONE_AND_TWO,
        ONE_EDITED,
        TWO_EDITED,
    );

    let answer = merge_check::check(&merged.request());

    assert_eq!(answer.status, merge_check::OK, "{:?}", answer.to_json());
    assert_eq!(answer.merge, answer.merged);
}

/// The corpus's text is not its canonical print ([warp#147]), and it still passes.
#[test]
fn requires_spec_a_real_corpus_file_merges_with_itself() {
    let spec = std::env::var("WARPBOOT_SPEC").expect("WARPBOOT_SPEC names a warp checkout");
    let corpus = fs::read_to_string(corpus_path(&spec)).expect("the corpus reads");

    let merged = Merge::build("git-corpus", "header.warp", &corpus, &corpus, &corpus);

    let answer = merge_check::check(&merged.request());

    assert_eq!(answer.status, merge_check::OK, "{:?}", answer.to_json());
}

/// The corpus's `header` example, whose text carries a hex literal and parens.
fn corpus_path(spec: &str) -> PathBuf {
    PathBuf::from(spec).join("examples/header/header.warp")
}
