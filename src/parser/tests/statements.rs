//! §4's tests.

use super::codes;

#[test]
fn a_statement_that_does_not_end_its_line_is_unexpected() {
    assert_eq!(
        codes("module a\n\nfn f() -> Unit {\n    let x = 1 let y = 2\n}\n"),
        ["WARP-E0019"]
    );
}
#[test]
fn a_block_that_never_closes_is_reported() {
    assert_eq!(
        codes("module a\n\nfn f() -> Unit {\n    let x = 1\n"),
        ["WARP-E0020"]
    );
}
