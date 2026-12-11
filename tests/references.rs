//! What a delete's reference check counts as a reference.
//!
//! `WARP-E0507` fires when another item "resolves a reference" to the item being
//! deleted. This is that question alone: a name that resolves to an item, written
//! where an item can be named, and not hidden by a binding of the same name.

use warpboot::references::Names;
use warpboot::tree::Item;

/// A module of the package: its path, and its items parsed from `source`.
fn module(path: &str, source: &str) -> (String, Vec<(String, Item)>) {
    let (file, diagnostics) = warpboot::parser::parse_text("a.warp", source);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let items = file
        .items
        .into_iter()
        .enumerate()
        .map(|(at, item)| (format!("{path}:{at}"), item))
        .collect();
    (path.to_owned(), items)
}

/// The IDs `module` of `package` resolves to from `name`.
fn named(package: &[(String, Vec<(String, Item)>)], module: &str, name: &str) -> Vec<String> {
    let names = Names::new(package);
    let (_, items) = package
        .iter()
        .find(|(path, _)| path == module)
        .expect("the module is in the package");
    let (_, item) = items
        .iter()
        .find(|(_, item)| item.name() == name)
        .unwrap_or_else(|| panic!("no item is named {name}"));
    names
        .of(module, item)
        .into_iter()
        .map(|reference| reference.item)
        .collect()
}

#[test]
fn a_call_names_the_function_it_calls() {
    let package = vec![module(
        "a",
        "module a\n\nfn caller() -> Int {\n    callee()\n}\n\nfn callee() -> Int {\n    1\n}\n",
    )];

    assert_eq!(named(&package, "a", "caller"), ["a:1"]);
    assert!(named(&package, "a", "callee").is_empty());
}

#[test]
fn a_binding_hides_an_item_of_the_same_name() {
    let package = vec![module(
        "a",
        "module a\n\nfn caller() -> Int {\n    let callee = 2\n    callee\n}\n\nfn callee() -> Int {\n    1\n}\n",
    )];

    assert!(
        named(&package, "a", "caller").is_empty(),
        "a local named callee is not the function"
    );
}

#[test]
fn a_binding_stops_hiding_after_its_block_ends() {
    let package = vec![module(
        "a",
        "module a\n\nfn caller() -> Int {\n    let n = {\n        let callee = 2\n        callee\n    }\n    callee()\n}\n\nfn callee() -> Int {\n    1\n}\n",
    )];

    assert_eq!(named(&package, "a", "caller"), ["a:1"]);
}

#[test]
fn a_binding_does_not_hide_a_path() {
    let package = vec![
        module(
            "a",
            "module a\n\nfn caller() -> Int {\n    b::callee()\n}\n",
        ),
        module("b", "module b\n\nfn callee() -> Int {\n    1\n}\n"),
    ];

    assert_eq!(named(&package, "a", "caller"), ["b:0"]);
}

#[test]
fn a_signature_names_the_types_it_mentions() {
    let package = vec![module(
        "a",
        "module a\n\nfn read(header: &Header) -> Int | Bad {\n    0\n}\n\ntype Header {\n    at: Int\n}\n\nerror Bad {\n    at: Int\n}\n",
    )];

    assert_eq!(named(&package, "a", "read"), ["a:1", "a:2"]);
}

#[test]
fn an_instruction_names_the_items_its_for_gives() {
    let package = vec![module(
        "a",
        "module a\n\nfn f() -> Int {\n    1\n}\n\ninstruction be_careful for [f] {\n    \"Check it.\"\n}\n",
    )];

    assert_eq!(named(&package, "a", "be_careful"), ["a:0"]);
}

#[test]
fn a_field_that_shares_an_items_name_is_not_a_reference() {
    let package = vec![module(
        "a",
        "module a\n\nfn caller(h: Header) -> Int {\n    h.callee\n}\n\nfn callee() -> Int {\n    1\n}\n\ntype Header {\n    callee: Int\n}\n",
    )];

    assert_eq!(
        named(&package, "a", "caller"),
        ["a:2"],
        "`h.callee` reads a field; the parameter's type is the reference"
    );
}

#[test]
fn a_name_that_resolves_to_no_item_is_not_a_reference() {
    let package = vec![module(
        "a",
        "module a\n\nfn caller() -> Int {\n    nothing_here()\n}\n",
    )];

    assert!(named(&package, "a", "caller").is_empty());
}

#[test]
fn a_parameter_hides_an_item_of_the_same_name() {
    let package = vec![module(
        "a",
        "module a\n\nfn caller(f: Int) -> Int {\n    f\n}\n\nfn f() -> Int {\n    1\n}\n",
    )];

    assert!(named(&package, "a", "caller").is_empty());
}

#[test]
fn a_match_arm_binds_only_inside_its_arm() {
    let package = vec![module(
        "a",
        "module a\n\nfn caller(p: Header) -> Int {\n    match p {\n        Header { f } => f\n    }\n}\n\nfn f() -> Int {\n    1\n}\n\ntype Header {\n    f: Int\n}\n",
    )];

    // The arm binds `f` from the field, so the arm's body does not name the
    // function; the type `Header` is named by both the parameter and the pattern.
    assert_eq!(named(&package, "a", "caller"), ["a:2"]);
}
