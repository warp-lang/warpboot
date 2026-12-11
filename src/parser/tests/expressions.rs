//! §5's tests.

use super::{clean, codes, function};
use crate::tree::{BinaryOp, Expr, Float, Item, Prim, Statement, StringPart, Ty};

#[test]
fn precedence_follows_the_table() {
    let function = function("module a\n\nfn f() -> Bool {\n    a & b == c || d + e * f < g\n}\n");

    let Some(Expr::Or(left, right)) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    assert!(matches!(
        **left,
        Expr::Binary {
            op: BinaryOp::BitAnd,
            ..
        }
    ));
    assert!(matches!(
        **right,
        Expr::Binary {
            op: BinaryOp::Lt,
            ..
        }
    ));
    assert!(matches!(
        **right,
        Expr::Binary {
            op: BinaryOp::Lt,
            ..
        }
    ));
    if let Expr::Binary { left, .. } = &**right {
        assert!(matches!(
            **left,
            Expr::Binary {
                op: BinaryOp::Add,
                ..
            }
        ));
    }
}
#[test]
fn the_unary_forms_and_a_cast_parse() {
    let function = function("module a\n\nfn f(p: &mut Int) -> Int {\n    -(*p as Int) + !0\n}\n");

    assert!(function.body.value.is_some());
    let Some(Expr::Binary { left, .. }) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    let Expr::Neg(inner) = &**left else {
        panic!("{left:?}");
    };
    assert!(matches!(**inner, Expr::Cast { .. }));
}
#[test]
fn literals_in_every_base_read_as_numbers() {
    let file = clean(
        "module a\n\nconst a: U32 = 0x10\nconst b: U32 = 0o17\nconst c: U32 = 0b1010\nconst d: U32 = 1_000\nconst e: F64 = 1.5e3\n",
    );

    let values: Vec<&Expr> = file
        .items
        .iter()
        .map(|item| match item {
            Item::Const(item) => &item.value,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(values[0], &Expr::Int(16));
    assert_eq!(values[1], &Expr::Int(15));
    assert_eq!(values[2], &Expr::Int(10));
    assert_eq!(values[3], &Expr::Int(1000));
    assert_eq!(values[4].clone(), Expr::Float(Float::of(1500.0)));
}
#[test]
fn a_string_carries_its_text_and_its_interpolations() {
    let function = function(
        "module a\n\nfn f(name: &String) -> String {\n    \"hi {name}, {{literal}} \\u{41}\"\n}\n",
    );

    let Some(Expr::String(parts)) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    assert_eq!(parts[0], StringPart::Text("hi ".to_owned()));
    assert_eq!(parts[1], StringPart::Expr(Expr::Name("name".to_owned())));
    assert_eq!(parts[2], StringPart::Text(", {literal} A".to_owned()));
}
#[test]
fn calls_indexes_fields_and_paths_are_postfix() {
    let function = function(
        "module a\n\nfn f(l: &List<Int>) -> Int {\n    std::read_u32(l, 0) + l.0 + l[1]\n}\n",
    );

    assert!(matches!(
        function.body.value.as_deref(),
        Some(Expr::Binary { .. })
    ));
}
#[test]
fn a_turbofish_carries_its_type_arguments() {
    let function = function("module a\n\nfn f() -> Int {\n    first::<Int>(l)\n}\n");

    let Some(Expr::Call { type_args, .. }) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    assert_eq!(type_args, &[Ty::Prim(Prim::Int)]);
}
#[test]
fn control_flow_parses() {
    let function = function(
        "module a\n\nfn f(n: Int) -> Int {\n    let mut total = 0\n    for i in l {\n        total = total + i\n    }\n    while total > 0 {\n        total = total - 1\n        if total == 3 {\n            continue\n        }\n    }\n    match n {\n        0 => 1\n        _ => 2\n    }\n}\n",
    );

    assert_eq!(function.body.statements.len(), 3);
    assert!(matches!(
        &function.body.value,
        Some(value) if matches!(**value, Expr::Match { .. })
    ));
}
#[test]
fn literals_structs_and_errors_are_expressions() {
    let function = function(
        "module a\n\nfn f() -> Int | BadMagic {\n    return error BadMagic { got: 0 }\n}\n",
    );

    let Some(Statement::Return {
        value: Some(Expr::ErrorLit { name, fields }),
        ..
    }) = function.body.statements.first()
    else {
        panic!("{:?}", function.body.statements);
    };
    assert_eq!(name, "BadMagic");
    assert_eq!(fields.len(), 1);
}
#[test]
fn a_struct_literal_is_an_expression() {
    let function = function("module a\n\nfn f() -> Point {\n    Point { x: 1, y: 2 }\n}\n");

    let Some(Expr::StructLit { name, fields }) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    assert_eq!(name, "Point");
    assert_eq!(fields.len(), 2);
}
#[test]
fn try_applies_to_the_whole_expression_to_its_right() {
    let function = function(
        "module a

fn f() -> Int {
    try g() + 1
}
",
    );

    let Some(Expr::Try(inner)) = function.body.value.as_deref() else {
        panic!("{:?}", function.body.value);
    };
    assert!(matches!(
        **inner,
        Expr::Binary {
            op: BinaryOp::Add,
            ..
        }
    ));
}
#[test]
fn an_interpolation_that_never_closes_is_reported() {
    assert_eq!(
        codes("module a\n\nfn f() -> String {\n    \"a {b\"\n}\n"),
        ["WARP-E0020"]
    );
}
