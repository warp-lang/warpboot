//! §2's tests.

use super::{clean, codes, function};
use crate::tree::{BinaryOp, Effect, Expr, Item, Prim, Ty};

#[test]
fn a_file_is_its_module_and_its_items() {
    let file = clean("module a::b\n\nfn f() -> Unit {\n    ()\n}\n");

    assert_eq!(file.module, ["a", "b"]);
    assert_eq!(file.items.len(), 1);
}
#[test]
fn a_file_without_a_module_declaration_says_so() {
    assert_eq!(codes("fn f() -> Unit {\n    ()\n}\n"), ["WARP-E0016"]);
}
#[test]
fn a_signature_carries_every_clause_in_its_order() {
    let function = function(
        "module a\n\nfn f(x: Int, y: &Bytes) -> Int effect {io, rand} requires x > 0 ensures x >= 1 {\n    x\n}\n",
    );

    assert_eq!(function.name, "f");
    assert_eq!(function.params.len(), 2);
    assert_eq!(
        function.params[1].ty,
        Ty::Ref {
            lifetime: None,
            ty: Box::new(Ty::Prim(Prim::Bytes))
        }
    );
    assert_eq!(function.returns, Ty::Prim(Prim::Int));
    assert_eq!(function.effects, [Effect::Io, Effect::Rand]);
    assert!(matches!(
        function.requires,
        Some(Expr::Binary {
            op: BinaryOp::Gt,
            ..
        })
    ));
    assert!(matches!(
        function.ensures,
        Some(Expr::Binary {
            op: BinaryOp::Ge,
            ..
        })
    ));
}
#[test]
fn a_type_item_is_a_struct_or_an_enum() {
    let file = clean(
        "module a\n\ntype Point {\n    x: Int\n    y: Int\n}\n\ntype Shape {\n    Dot {\n        at: Point\n    }\n    Empty\n}\n",
    );

    match &file.items[0] {
        Item::Type(item) => {
            assert_eq!(item.fields.len(), 2);
            assert!(item.variants.is_empty());
        }
        other => panic!("{other:?}"),
    }
    match &file.items[1] {
        Item::Type(item) => {
            assert!(item.fields.is_empty());
            assert_eq!(item.variants.len(), 2);
            assert_eq!(item.variants[0].fields.len(), 1);
        }
        other => panic!("{other:?}"),
    }
}
#[test]
fn a_type_body_that_mixes_fields_and_variants_is_reported() {
    assert_eq!(
        codes("module a\n\ntype X {\n    a: Int\n    B\n}\n"),
        ["WARP-E0005"]
    );
}
#[test]
fn the_other_item_forms_parse() {
    let file = clean(
        "module a\n\nerror ShortBuffer\n\nerror BadMagic {\n    got: U32\n}\n\nconst n: U32 = 0x5741\n\nprimitive fn read_file(path: &String) -> Bytes | IoError effect {io}\n\ninstruction be_careful {\n    \"Read the bytes before trusting the header.\"\n}\n\nskill parse_first for [n] {\n    \"Parse the header before the body.\"\n}\n",
    );

    assert_eq!(file.items.len(), 6);
    assert!(matches!(file.items[0], Item::Error(_)));
    assert!(matches!(file.items[1], Item::Error(_)));
    assert!(matches!(file.items[2], Item::Const(_)));
    assert!(matches!(file.items[3], Item::Primitive(_)));
    match &file.items[4] {
        Item::Instruction(item) => assert!(item.items.is_empty()),
        other => panic!("{other:?}"),
    }
    match &file.items[5] {
        Item::Skill(item) => assert_eq!(item.items, ["n"]),
        other => panic!("{other:?}"),
    }
}
#[test]
fn a_fn_without_a_body_is_missing_one() {
    assert_eq!(codes("module a\n\nfn f() -> Unit\n"), ["WARP-E0008"]);
}
#[test]
fn an_empty_effect_set_is_a_second_spelling() {
    assert_eq!(
        codes("module a\n\nfn f() -> Unit effect {} {\n    ()\n}\n"),
        ["WARP-E0004"]
    );
}
#[test]
fn an_example_binds_to_the_item_above_it() {
    let file = clean(
        "module a

fn f() -> Int {
    2
}

example \"doubles\" {
    std::assert(f() == 2)
}
",
    );

    let Item::Fn(function) = &file.items[0] else {
        panic!("{:?}", file.items);
    };
    assert_eq!(function.examples.len(), 1, "{function:?}");
    assert_eq!(function.examples[0].name, "doubles");
    assert!(matches!(
        function.examples[0].body.value.as_deref(),
        Some(Expr::Call { .. })
    ));
}
#[test]
fn an_example_with_no_item_above_it_is_an_orphan() {
    assert_eq!(
        codes("module a\n\nexample \"nothing\" {\n    ()\n}\n"),
        ["WARP-E0006"]
    );
}
