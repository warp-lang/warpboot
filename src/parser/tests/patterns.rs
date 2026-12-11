//! §6's tests.

use super::function;
use crate::tree::{Expr, Pattern};

#[test]
fn patterns_bind_literals_variants_and_tuples() {
    let function = function(
        "module a\n\nfn f() -> Int {\n    match p {\n        _ => 0\n        (a, b) => 1\n        BadMagic { got } => 2\n        ShortBuffer => 3\n    }\n}\n",
    );

    let Some(Expr::Match { arms, .. }) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    assert_eq!(arms[0].pattern, Pattern::Wild);
    assert!(matches!(arms[1].pattern, Pattern::Tuple(_)));
    assert!(matches!(
        &arms[2].pattern,
        Pattern::Variant { fields: Some(fields), .. } if fields.len() == 1
    ));
    assert_eq!(
        arms[3].pattern,
        Pattern::Variant {
            path: vec!["ShortBuffer".to_owned()],
            fields: None
        }
    );
}
#[test]
fn a_pattern_names_a_case_by_the_path_that_declares_it() {
    let function = function(
        "module a\n\nfn f() -> Int {\n    match p {\n        std::IoError => 0\n        a::b::Missing => 1\n        Empty {\n            got,\n        } => 2\n    }\n}\n",
    );

    let Some(Expr::Match { arms, .. }) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    assert_eq!(
        arms[0].pattern,
        Pattern::Variant {
            path: vec!["std".to_owned(), "IoError".to_owned()],
            fields: None
        }
    );
    assert_eq!(
        arms[1].pattern,
        Pattern::Variant {
            path: vec!["a".to_owned(), "b".to_owned(), "Missing".to_owned()],
            fields: None
        }
    );
    assert!(matches!(
        &arms[2].pattern,
        Pattern::Variant { path, fields: Some(fields) }
            if path == &["Empty".to_owned()] && fields.len() == 1
    ));
}
