//! §2.1's tests.

use super::{codes, function};
use crate::tree::Statement;

#[test]
fn doc_text_belongs_to_the_item_below_it() {
    let function =
        function("module a\n\n// The first line.\n// The second.\nfn f() -> Unit {\n    ()\n}\n");

    assert_eq!(function.doc, ["The first line.", "The second."]);
}
#[test]
fn doc_text_separated_by_a_blank_line_is_misplaced() {
    assert_eq!(
        codes("module a\n\n// Not about anything.\n\nfn f() -> Unit {\n    ()\n}\n"),
        ["WARP-E0003"]
    );
}
#[test]
fn a_comment_after_code_is_a_remark_on_the_node_whose_line_it_ends() {
    let function = function(
        "module a\n\nfn f() -> Unit {\n    let x = 1 // the binding\n    x // the value\n}\n",
    );

    match &function.body.statements[0] {
        Statement::Let(binding) => assert_eq!(binding.remark.as_deref(), Some("the binding")),
        other => panic!("{other:?}"),
    }
    assert_eq!(function.body.value_remark.as_deref(), Some("the value"));
}
#[test]
fn a_remark_on_a_line_no_node_owns_is_misplaced() {
    assert_eq!(
        codes(
            "module a\n\nfn f(x: Bool) -> Int {\n    if x { // which branch\n        1\n    } else {\n        2\n    }\n}\n"
        ),
        ["WARP-E0003"]
    );
}
