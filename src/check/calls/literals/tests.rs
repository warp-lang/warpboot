//! What a literal's type is: the integer's range, the string's text, and the
//! positions that fix them ([types.md] §7, §8; [decision 0020]).
//!
//! The `fits` cases are the module's own arithmetic; the rest run the checker on
//! a throwaway package, so they assert the objects a client reads.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [decision 0020]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0020-a-string-literal-borrows-a-string.md

use serde_json::json;

use crate::check::calls::TYPE_MISMATCH;
use crate::check::calls::tests::Case;
use crate::tree::Prim;
use crate::types::Type;

use super::*;

fn int() -> Type {
    Type::Prim(Prim::Int)
}

fn u32() -> Type {
    Type::Prim(Prim::U32)
}

#[test]
fn an_int_literal_fits_both_ends_of_its_range() {
    assert!(fits(true, 1u128 << 63, &int()), "-9223372036854775808");
    assert!(
        fits(false, (1u128 << 63) - 1, &int()),
        "9223372036854775807"
    );
    assert!(!fits(false, 1u128 << 63, &int()), "one past the top");
    assert!(
        !fits(true, (1u128 << 63) + 1, &int()),
        "one past the bottom"
    );
}

#[test]
fn a_u32_literal_is_never_negative_and_fits_at_its_top() {
    assert!(fits(false, 0, &u32()));
    assert!(fits(false, u128::from(u32::MAX), &u32()));
    assert!(!fits(false, u128::from(u32::MAX) + 1, &u32()));
    assert!(!fits(true, 1, &u32()), "-1");
    assert!(fits(true, 0, &u32()), "-0 is zero");
}

#[test]
fn a_literal_takes_the_type_its_position_writes() {
    let case = Case::new("literal-fixed");
    case.write(
        "a.warp",
        "module a\n\nfn id(n: U32) -> U32 {\n    n\n}\n\nfn use() -> U32 {\n    let a: U32 = 1\n    let b: Int = -1\n    let c: U32 = id(7)\n    a + c\n}\n",
    );

    assert!(
        case.objects().is_empty(),
        "an annotation, a parameter and a return fix the literal; {:#?}",
        case.objects()
    );
}

#[test]
fn a_literal_that_does_not_fit_the_type_it_was_given_is_out_of_range() {
    let case = Case::new("literal-range");
    case.write(
        "a.warp",
        "module a\n\nfn top() -> U32 {\n    let n: U32 = 4294967296\n    n\n}\n\nfn negative() -> U32 {\n    let n: U32 = -1\n    n\n}\n",
    );

    let objects = case.objects();
    assert_eq!(objects.len(), 2, "{objects:#?}");
    for object in &objects {
        assert_eq!(object["code"], OUT_OF_RANGE);
        assert_eq!(object["message"]["template"], RANGE_TEMPLATE);
        assert_eq!(
            object["message"]["params"],
            json!({}),
            "the catalog's row carries no parameter"
        );
        assert!(object.get("types").is_none(), "E0203 compares no two types");
        assert!(object.get("fix").is_none(), "the row offers none");
    }

    let mut covered: Vec<String> = objects.iter().map(|object| case.covered(object)).collect();
    covered.sort();
    assert_eq!(covered, ["-1", "4294967296"]);
}

#[test]
fn an_inferred_literal_is_int_and_a_float_is_f64_in_every_position() {
    let case = Case::new("literal-default");
    case.write(
        "a.warp",
        "module a\n\nfn inferred() -> () {\n    let x = 1\n    let y: U32 = x\n    ()\n}\n\nfn float() -> () {\n    let z: Int = 1.5\n    ()\n}\n",
    );

    let objects = case.objects();
    assert_eq!(objects.len(), 2, "{objects:#?}");
    let mut types: Vec<serde_json::Value> = objects
        .iter()
        .map(|object| object["types"].clone())
        .collect();
    types.sort_by_key(|types| types["found"].as_str().unwrap_or_default().to_owned());
    assert_eq!(
        types,
        [
            json!({ "expected": "Int", "found": "F64" }),
            json!({ "expected": "U32", "found": "Int" })
        ]
    );
    assert!(
        objects.iter().all(|object| object.get("fix").is_some()),
        "§7 casts both of these"
    );
}

#[test]
fn a_literal_whose_text_is_in_the_source_is_a_shared_borrow_of_a_string() {
    let case = Case::new("string-borrow");
    case.write(
        "a.warp",
        "module a\n\nfn linear(s: &String) -> () {\n    ()\n}\n\nfn returned() -> &String {\n    \"hello\"\n}\n\nfn bound() -> () {\n    let line = \"hello\"\n    let again: &String = line\n    linear(\"hello\")\n    ()\n}\n",
    );

    assert!(
        case.objects().is_empty(),
        "a returned literal, a bound one and an argument are all `&String`; {:#?}",
        case.objects()
    );
}

#[test]
fn an_interpolated_literal_is_an_owned_string_and_a_source_one_is_not() {
    let case = Case::new("string-interpolated");
    case.write(
        "a.warp",
        "module a\n\nfn owned(name: &String) -> String {\n    \"hello, {name}\"\n}\n\nfn borrowed() -> () {\n    let text: String = \"hello\"\n    ()\n}\n",
    );

    let objects = case.objects();
    assert_eq!(objects.len(), 1, "{objects:#?}");
    let object = &objects[0];
    assert_eq!(object["code"], TYPE_MISMATCH);
    assert_eq!(
        object["types"],
        json!({ "expected": "String", "found": "&String" })
    );
    assert_eq!(case.covered(object), "\"hello\"");
    assert!(
        object.get("fix").is_none(),
        "§7 has no cast between a reference and its referent"
    );
}
