//! `merge-check`, from four trees to an answer and an exit code.
//!
//! The cases are [decision 0004] read as behaviour: two sides that edit different
//! items compose, two sides that edit one item do not, a retire beside a survivor
//! is refused, two births of one name are refused, and a merge nobody can derive
//! is not a pass. The scenarios are written as text here; the ones that must go
//! through real `git merge` are in `merge_check_git.rs`.
//!
//! [decision 0004]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0004-merges-are-verified-not-performed.md

mod support;

use serde_json::{Value, json};
use support::{build, codes, four, items, run, stdout};
use warpboot::merge_check;

const ONE_AND_TWO: &str =
    "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";

const ONE_EDITED: &str =
    "module a\n\nfn one() -> Int {\n    10\n}\n\nfn two() -> Int {\n    2\n}\n";

const TWO_EDITED: &str =
    "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    20\n}\n";

const BOTH_EDITED: &str =
    "module a\n\nfn one() -> Int {\n    10\n}\n\nfn two() -> Int {\n    20\n}\n";

const PAIR: &str = "module a\n\nfn pair() -> Int {\n    let a = 1\n    let b = 2\n    let c = 3\n    let d = 4\n    let e = 5\n    let f = 6\n    let g = 7\n    let h = 8\n    a + b + c + d + e + f + g + h\n}\n";

const PAIR_OURS: &str = "module a\n\nfn pair() -> Int {\n    let a = 10\n    let b = 2\n    let c = 3\n    let d = 4\n    let e = 5\n    let f = 6\n    let g = 7\n    let h = 8\n    a + b + c + d + e + f + g + h\n}\n";

const PAIR_THEIRS: &str = "module a\n\nfn pair() -> Int {\n    let a = 1\n    let b = 2\n    let c = 3\n    let d = 4\n    let e = 5\n    let f = 6\n    let g = 7\n    let h = 80\n    a + b + c + d + e + f + g + h\n}\n";

const PAIR_BOTH: &str = "module a\n\nfn pair() -> Int {\n    let a = 10\n    let b = 2\n    let c = 3\n    let d = 4\n    let e = 5\n    let f = 6\n    let g = 7\n    let h = 80\n    a + b + c + d + e + f + g + h\n}\n";

const CALLER_AND_CALLEE: &str =
    "module a\n\nfn caller() -> Int {\n    callee()\n}\n\nfn callee() -> Int {\n    1\n}\n";

const CALLER_ONLY: &str = "module a\n\nfn caller() -> Int {\n    callee()\n}\n";

const ONE: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn y() -> Int {\n    2\n}\n\nfn z() -> Int {\n    3\n}\n";

const ONE_AND_HELPER_A: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn y() -> Int {\n    2\n}\n\nfn z() -> Int {\n    3\n}\n\nfn helper() -> Int {\n    4\n}\n";

const ONE_AND_HELPER_B: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn helper() -> Int {\n    5\n}\n\nfn y() -> Int {\n    2\n}\n\nfn z() -> Int {\n    3\n}\n";

const TWO_HELPERS: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn helper() -> Int {\n    5\n}\n\nfn y() -> Int {\n    2\n}\n\nfn z() -> Int {\n    3\n}\n\nfn helper() -> Int {\n    4\n}\n";

#[test]
fn two_sides_that_edit_different_items_compose() {
    let (base, ours, theirs, merge) =
        four("disjoint", ONE_AND_TWO, ONE_EDITED, TWO_EDITED, BOTH_EDITED);

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::OK, "{:?}", answer.to_json());
    assert!(answer.diagnostics.is_empty(), "{:?}", answer.diagnostics);
    assert!(answer.differing.is_empty(), "{:?}", answer.differing);
    assert_eq!(
        answer.merge, answer.merged,
        "the merge is exactly what the two sides compose"
    );
}

#[test]
fn two_sides_that_edit_one_item_are_refused_and_the_item_is_named() {
    let (base, ours, theirs, merge) = four("one-item", PAIR, PAIR_OURS, PAIR_THEIRS, PAIR_BOTH);

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::ERRORS);
    assert_eq!(codes(&answer), ["WARP-E0502"]);
    let named = items(&answer);
    assert_eq!(named.len(), 1, "{named:?}");
    assert!(named[0].starts_with("w1:"), "{named:?}");
    assert!(answer.merged.is_none(), "an unsound merge composes nothing");
}

#[test]
fn a_side_that_retires_an_item_a_surviving_item_names_is_refused() {
    let (base, ours, theirs, merge) = four(
        "retired",
        CALLER_AND_CALLEE,
        CALLER_AND_CALLEE,
        CALLER_ONLY,
        CALLER_ONLY,
    );

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::ERRORS);
    assert_eq!(codes(&answer), ["WARP-E0507"]);
    let finding = &answer.diagnostics[0];
    assert_eq!(finding.name, "callee");
    assert_eq!(finding.related.len(), 1, "the caller that still names it");
    assert!(finding.related[0].item.starts_with("w1:"));
    assert_ne!(finding.related[0].item, finding.item);
}

#[test]
fn two_sides_that_birth_one_name_in_one_module_are_refused() {
    let (base, ours, theirs, merge) = four(
        "two-births",
        ONE,
        ONE_AND_HELPER_A,
        ONE_AND_HELPER_B,
        TWO_HELPERS,
    );

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::ERRORS);
    assert_eq!(codes(&answer), ["WARP-E0505"], "{:?}", answer.diagnostics);
    assert_eq!(answer.diagnostics[0].name, "helper");
}

#[test]
fn a_rename_beside_an_edit_is_refused_until_warp148_says_otherwise() {
    let renamed = "module a\n\nfn renamed() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";
    let merged = "module a\n\nfn renamed() -> Int {\n    10\n}\n\nfn two() -> Int {\n    2\n}\n";
    let (base, ours, theirs, merge) = four("rename", ONE_AND_TWO, renamed, ONE_EDITED, merged);

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::ERRORS);
    assert!(!answer.diagnostics.is_empty(), "{:?}", answer.diagnostics);
}

#[test]
fn no_merge_result_is_not_applicable_and_is_never_a_pass() {
    let (base, ours, theirs, _merge) =
        four("no-merge", ONE_AND_TWO, ONE_EDITED, TWO_EDITED, BOTH_EDITED);

    let answer = merge_check::check(&build(&base, &ours, &theirs, None));
    let object = answer.to_json();

    assert_eq!(answer.status, merge_check::NOT_APPLICABLE);
    assert_eq!(object["status"], "not-applicable");
    assert!(
        object["because"]
            .as_str()
            .is_some_and(|why| why.contains("merge")),
        "{object}"
    );
    assert!(object["merged"].is_null());
    assert_eq!(object["diagnostics"], json!([]));
}

#[test]
fn trees_with_no_warp_item_are_not_applicable() {
    let (base, ours, theirs, merge) = four("empty", "", "", "", "");

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::NOT_APPLICABLE);
    assert!(
        answer
            .because
            .is_some_and(|why| why.contains("no Warp item"))
    );
}

#[test]
fn a_merge_someone_edited_by_hand_disagrees_with_its_composition() {
    let edited = format!("{}\nfn extra() -> Int {{\n    9\n}}\n", BOTH_EDITED);
    let (base, ours, theirs, merge) =
        four("hand-edited", ONE_AND_TWO, ONE_EDITED, TWO_EDITED, &edited);

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::ERRORS);
    assert!(answer.diagnostics.is_empty());
    assert_eq!(answer.differing.len(), 1, "{:?}", answer.differing);
    assert_eq!(answer.differing[0].module, "a");
    assert!(
        answer.differing[0]
            .item
            .as_deref()
            .is_some_and(|id| id.starts_with("w1:"))
    );
}

#[test]
fn a_tree_that_does_not_read_is_could_not_decide() {
    let (base, ours, theirs, merge) = four(
        "unreadable",
        ONE_AND_TWO,
        ONE_EDITED,
        TWO_EDITED,
        "module a\n\nfn one( -> Int {\n    1\n}\n",
    );

    let answer = merge_check::check(&build(&base, &ours, &theirs, Some(&merge)));

    assert_eq!(answer.status, merge_check::INCOMPLETE);
    assert!(!answer.incomplete.is_empty());
    assert!(answer.incomplete.iter().any(|(path, _)| path == "a.warp"));
}

#[test]
fn a_missing_tree_is_could_not_decide_and_names_the_path() {
    let (base, ours, theirs, merge) =
        four("missing", ONE_AND_TWO, ONE_EDITED, TWO_EDITED, BOTH_EDITED);
    let mut request = build(&base, &ours, &theirs, Some(&merge));
    request.ours = base.root.join("nowhere");

    let answer = merge_check::check(&request);

    assert_eq!(answer.status, merge_check::INCOMPLETE);
    assert_eq!(answer.incomplete.len(), 1);
    assert!(answer.incomplete[0].0.ends_with("nowhere"));
}

#[test]
fn the_exit_codes_are_the_contracts() {
    let (base, ours, theirs, merge) =
        four("codes-ok", ONE_AND_TWO, ONE_EDITED, TWO_EDITED, BOTH_EDITED);
    let ok = run(&[
        "merge-check",
        base.path(),
        ours.path(),
        theirs.path(),
        "--merge",
        merge.path(),
    ]);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(stdout(&ok).contains("status: ok"), "{}", stdout(&ok));

    let (base, ours, theirs, merge) = four("codes-errors", PAIR, PAIR_OURS, PAIR_THEIRS, PAIR_BOTH);
    let errors = run(&[
        "merge-check",
        base.path(),
        ours.path(),
        theirs.path(),
        "--merge",
        merge.path(),
    ]);
    assert_eq!(errors.status.code(), Some(1));
    assert!(
        stdout(&errors).contains("WARP-E0502"),
        "{}",
        stdout(&errors)
    );

    let (base, ours, theirs, _merge) =
        four("codes-na", ONE_AND_TWO, ONE_EDITED, TWO_EDITED, BOTH_EDITED);
    let applicable = run(&["merge-check", base.path(), ours.path(), theirs.path()]);
    assert_eq!(applicable.status.code(), Some(0));
    assert!(
        stdout(&applicable).contains("not applicable"),
        "{}",
        stdout(&applicable)
    );

    let (base, ours, theirs, merge) = four(
        "codes-undecided",
        ONE_AND_TWO,
        ONE_EDITED,
        TWO_EDITED,
        "module a\n\nfn one( -> Int {\n",
    );
    let undecided = run(&[
        "merge-check",
        base.path(),
        ours.path(),
        theirs.path(),
        "--merge",
        merge.path(),
    ]);
    assert_eq!(undecided.status.code(), Some(3), "{}", stdout(&undecided));

    let usage = run(&["merge-check", "only-one-tree"]);
    assert_eq!(usage.status.code(), Some(2));
}

#[test]
fn the_cli_answer_is_the_serve_answer() {
    let (base, ours, theirs, merge) = four("both-ways", PAIR, PAIR_OURS, PAIR_THEIRS, PAIR_BOTH);
    let (base, ours, theirs, merged) = (base.path(), ours.path(), theirs.path(), merge.path());

    let cli: Value = serde_json::from_str(
        stdout(&run(&[
            "merge-check",
            "--json",
            base,
            ours,
            theirs,
            "--merge",
            merged,
        ]))
        .trim(),
    )
    .expect("one object");

    let request = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"merge-check\",\"params\":{{\"common\":{},\"ours\":{},\"theirs\":{},\"merge\":{}}}}}\n",
        json!(base),
        json!(ours),
        json!(theirs),
        json!(merged)
    );
    let mut out = Vec::new();
    warpboot::rpc::serve(request.as_bytes(), &mut out).expect("a session runs");
    let response: Value =
        serde_json::from_str(String::from_utf8(out).expect("UTF-8").trim()).expect("one object");

    assert_eq!(response["result"], cli, "the CLI is a subset of serve (§9)");
}

#[test]
fn a_question_with_no_merge_answers_the_same_object_both_ways() {
    let (base, ours, theirs, _merge) = four(
        "both-ways-na",
        ONE_AND_TWO,
        ONE_EDITED,
        TWO_EDITED,
        BOTH_EDITED,
    );
    let (base, ours, theirs) = (base.path(), ours.path(), theirs.path());

    let cli: Value =
        serde_json::from_str(stdout(&run(&["merge-check", "--json", base, ours, theirs])).trim())
            .expect("one object");

    let request = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"merge-check\",\"params\":{{\"common\":{},\"ours\":{},\"theirs\":{}}}}}\n",
        json!(base),
        json!(ours),
        json!(theirs)
    );
    let mut out = Vec::new();
    warpboot::rpc::serve(request.as_bytes(), &mut out).expect("a session runs");
    let response: Value =
        serde_json::from_str(String::from_utf8(out).expect("UTF-8").trim()).expect("one object");

    assert_eq!(response["result"], cli);
}
