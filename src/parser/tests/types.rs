//! §3's tests.

use super::function;
use crate::tree::{Prim, Ty, TypeParam};

#[test]
fn a_union_return_type_names_its_errors() {
    let function = function("module a\n\nfn f() -> Int | BadMagic | ShortBuffer {\n    0\n}\n");

    assert_eq!(
        function.returns,
        Ty::Union(vec![
            Ty::Prim(Prim::Int),
            Ty::Named {
                path: vec!["BadMagic".to_owned()],
                args: Vec::new()
            },
            Ty::Named {
                path: vec!["ShortBuffer".to_owned()],
                args: Vec::new()
            },
        ])
    );
}
#[test]
fn types_cover_references_generics_fn_and_tuples() {
    let function = function(
        "module a\n\nfn f<'a, T>(a: &'a mut List<T>, b: fn(Int) -> Bool, c: (Int, U32), d: lexer::Token<T>) -> () {\n    ()\n}\n",
    );

    assert_eq!(
        function.type_params,
        [
            TypeParam::Lifetime("'a".to_owned()),
            TypeParam::Type("T".to_owned())
        ]
    );
    assert!(matches!(
        function.params[0].ty,
        Ty::RefMut {
            lifetime: Some(_),
            ..
        }
    ));
    assert!(matches!(function.params[1].ty, Ty::Fn { .. }));
    assert!(matches!(function.params[2].ty, Ty::Tuple(_)));
    assert_eq!(function.returns, Ty::Unit);
}
