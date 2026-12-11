//! §2's tests: an item and each part of it.

use serde_json::Value;

use super::{FUNCTION, item_of, tree};
use crate::canonical;
use crate::decode::{MALFORMED, NOT_REPLACEABLE, Part, append, item, kind_name, replace};
use crate::tree::{Effect, Item, Ty};

#[test]
fn an_item_decodes_to_itself() {
    let item = tree(FUNCTION).remove(0);
    let bytes: Value = serde_json::from_str(&canonical::item(&item)).expect("JSON");
    assert_eq!(item_of(&bytes), item);
}

#[test]
fn every_item_kind_decodes_to_itself() {
    let source = concat!(
        "pub fn f() -> Int {
    1
}
",
        "
",
        "pub type Header {
    kind: Int
}
",
        "
",
        "pub error Empty {
    at: Int
}
",
        "
",
        "pub const limit: Int = 10
",
        "
",
        "pub primitive fn read(fd: Int) -> Bytes effect {io}
",
        "
",
        "instruction be_careful {
    \"Do not lose the header.\"
}
",
        "
",
        "skill guard for [f] {
    \"Keep the invariant.\"
}
",
    );

    let items = tree(source);
    assert_eq!(items.len(), 7, "one of each kind");
    for item in items {
        let bytes: Value = serde_json::from_str(&canonical::item(&item)).expect("JSON");
        assert_eq!(item_of(&bytes), item, "{}", kind_name(&item));
    }
}

#[test]
fn a_replacement_changes_only_its_part() {
    let item = tree(FUNCTION).remove(0);
    let body: Value = serde_json::from_str(
        "{\"statements\":[],\"value\":null,\"value_remark\":null,\"remark\":null}",
    )
    .expect("JSON");

    let replaced = replace(&item, Part::Body, &body).expect("a body is replaceable");
    let Item::Fn(before) = &item else {
        panic!("the case is a function");
    };
    let Item::Fn(after) = &replaced else {
        panic!("the case is still a function");
    };

    assert_eq!(after.name, before.name);
    assert_eq!(after.requires, before.requires);
    assert!(after.body.statements.is_empty());
    assert_eq!(after.body.value, None);
    assert_eq!(after.doc, before.doc);
}

#[test]
fn a_signature_replacement_carries_every_interface_key() {
    let item = tree(FUNCTION).remove(0);
    let signature: Value = serde_json::from_str(
            "{\"public\":true,\"name\":\"parse\",\"type_params\":[],\"params\":[],\"returns\":{\"kind\":\"unit\"},\"effects\":[\"net\"],\"requires\":null,\"ensures\":null}",
        )
        .expect("JSON");

    let replaced = replace(&item, Part::Signature, &signature).expect("a signature replaces");
    let Item::Fn(after) = &replaced else {
        panic!("the case is still a function");
    };

    assert!(after.public);
    assert_eq!(after.effects, [Effect::Net]);
    assert_eq!(after.returns, Ty::Unit);
    assert_eq!(after.params, Vec::new());
    assert_eq!(after.requires, None);
    assert!(!after.body.statements.is_empty(), "the body is untouched");
}

#[test]
fn docs_and_examples_are_arrays() {
    let item = tree(FUNCTION).remove(0);

    let docs: Value = serde_json::from_str("[\"One line.\", \"Two.\"]").expect("JSON");
    let Item::Fn(after) = replace(&item, Part::Docs, &docs).expect("docs replace") else {
        panic!("a function");
    };
    assert_eq!(after.doc, ["One line.", "Two."]);
    assert!(!after.body.statements.is_empty(), "the body is untouched");

    let examples: Value = serde_json::from_str(
            "[{\"name\":\"it parses\",\"body\":{\"statements\":[],\"value\":null,\"value_remark\":null,\"remark\":null},\"remark\":null,\"close_remark\":null}]",
        )
        .expect("JSON");
    let Item::Fn(after) = replace(&item, Part::Examples, &examples).expect("examples replace")
    else {
        panic!("a function");
    };
    assert_eq!(after.examples.len(), 1);
    assert_eq!(after.examples[0].name, "it parses");
}

#[test]
fn an_unknown_key_is_refused_rather_than_dropped() {
    let mut bytes: Value =
        serde_json::from_str(&canonical::item(&tree(FUNCTION).remove(0))).expect("JSON");
    bytes["colour"] = Value::String("red".to_owned());

    let failure = item(&bytes).expect_err("the node is not the shape of an item");
    assert_eq!(failure.code, MALFORMED);
    assert!(failure.message.contains("colour"), "{}", failure.message);
}

#[test]
fn a_missing_key_is_refused() {
    let mut bytes: Value =
        serde_json::from_str(&canonical::item(&tree(FUNCTION).remove(0))).expect("JSON");
    bytes.as_object_mut().expect("an object").remove("requires");

    let failure = item(&bytes).expect_err("a function has a `requires`");
    assert_eq!(failure.code, MALFORMED);
    assert!(failure.message.contains("requires"), "{}", failure.message);
}

#[test]
fn a_body_on_a_primitive_is_not_replaceable() {
    let primitive = tree("primitive fn read(fd: Int) -> Bytes effect {io}\n").remove(0);
    let body: Value = serde_json::from_str("{\"text\":\"no\"}").expect("JSON");

    let failure = replace(&primitive, Part::Body, &body).expect_err("there is no body");
    assert_eq!(failure.code, NOT_REPLACEABLE);
    assert!(failure.message.contains("primitive"), "{}", failure.message);
}

#[test]
fn an_example_cannot_be_appended_to_an_instruction() {
    let instruction = tree("instruction t {\n    \"Text.\"\n}\n").remove(0);
    let none: Value = serde_json::from_str("[]").expect("JSON");

    let failure = append(&instruction, &none).expect_err("no examples to append to");
    assert_eq!(failure.code, NOT_REPLACEABLE);
}

#[test]
fn an_append_adds_to_the_end() {
    let item = tree(FUNCTION).remove(0);
    let one: Value = serde_json::from_str(
            "[{\"name\":\"added\",\"body\":{\"statements\":[],\"value\":null,\"value_remark\":null,\"remark\":null},\"remark\":null,\"close_remark\":null}]",
        )
        .expect("JSON");

    let Item::Fn(after) = append(&item, &one).expect("an append") else {
        panic!("a function");
    };
    assert_eq!(after.examples.len(), 1);
    assert_eq!(after.examples[0].name, "added");
}
