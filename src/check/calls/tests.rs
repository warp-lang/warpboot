//! What a call, an operand, a return, a `let` and a condition produce.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::check::{self, Request};
use crate::package::Package;

use super::*;

/// A throwaway package under the system temp directory.
struct Case {
    root: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("warpboot-calls-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        Self { root }
    }

    fn write(&self, file: &str, contents: &str) -> &Self {
        let path = self.root.join(file);
        fs::create_dir_all(path.parent().expect("a file has a directory"))
            .expect("the file's directory is writable");
        fs::write(path, contents).expect("the file is writable");
        self
    }

    fn answer(&self, only: Vec<String>) -> check::Answer {
        check::run(&Request {
            roots: vec![self.root.clone()],
            only,
        })
    }

    fn objects(&self) -> Vec<Value> {
        self.answer(Vec::new())
            .diagnostics
            .iter()
            .map(|found| found.to_json())
            .collect()
    }

    /// The code of every diagnostic, in the order the answer sorted them.
    fn codes(&self) -> Vec<String> {
        self.objects()
            .iter()
            .map(|object| object["code"].as_str().expect("a code").to_owned())
            .collect()
    }

    /// The item's printed form, which a span is offsets into.
    fn printed(&self, id: &str) -> String {
        let package = Package::read(&self.root).expect("the package reads");
        let (_, assigned) = package.item(id).expect("the answer named a package item");
        crate::printer::item_with_spans(&assigned.item)
            .text()
            .to_owned()
    }

    /// The text the object's span covers, which is how a span is asserted.
    fn covered(&self, object: &Value) -> String {
        let id = object["item"].as_str().expect("an item-spanned object");
        let from = object["span"]["from"].as_u64().expect("a start") as usize;
        let to = object["span"]["to"].as_u64().expect("an end") as usize;
        self.printed(id)[from..to].to_owned()
    }

    /// The id of the item named `name`, which `only` needs.
    fn id(&self, name: &str) -> String {
        let package = Package::read(&self.root).expect("the package reads");
        for module in package.modules() {
            for assigned in &module.items {
                if assigned.item.name() == name {
                    return assigned.id.clone();
                }
            }
        }
        panic!("the case declares no `{name}`");
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A library that declares `one`, which takes one `Int` and returns it.
const ONE: &str = "module a\n\nfn one(n: Int) -> Int {\n    return n\n}\n";

#[test]
fn a_wrong_count_is_one_diagnostic_that_names_the_callee_it_could_not_fill() {
    let case = Case::new("count");
    case.write(
        "a.warp",
        &format!("{ONE}\nfn bad() -> Int {{\n    one(1, 2)\n}}\n"),
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    let object = &objects[0];
    assert_eq!(object["code"], ARGUMENT_COUNT);
    assert_eq!(object["message"]["template"], COUNT_TEMPLATE);
    assert_eq!(
        object["message"]["params"],
        json!({ "callee": case.id("one"), "takes": "1", "given": "2" })
    );
    assert!(object.get("types").is_none(), "a count compares no types");
    assert!(
        object.get("fix").is_none(),
        "§3 derives no repair for a count"
    );
    assert_eq!(case.covered(object), "one(1, 2)");
}

#[test]
fn a_wrong_count_reports_no_argument_type_as_well() {
    let case = Case::new("count-first");
    case.write(
        "a.warp",
        &format!("{ONE}\nfn bad(u: U32, s: &String) -> Int {{\n    one(u, s)\n}}\n"),
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(objects[0]["code"], ARGUMENT_COUNT);
    assert_eq!(objects[0]["message"]["params"]["given"], "2");
}

#[test]
fn a_wrong_count_through_a_binding_names_no_item_and_is_not_reported() {
    let case = Case::new("count-binding");
    case.write(
        "a.warp",
        &format!(
            "{ONE}
fn bad() -> Int {{
    let f = one
    f(1, 2)
}}
"
        ),
    );

    assert!(case.objects().is_empty(), "{:#?}", case.objects());
}

#[test]
fn an_argument_of_another_type_carries_both_types_and_a_cast() {
    let case = Case::new("argument");
    case.write(
        "a.warp",
        &format!("{ONE}\nfn bad(u: U32) -> Int {{\n    one(u)\n}}\n"),
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    let object = &objects[0];
    assert_eq!(object["code"], TYPE_MISMATCH);
    assert_eq!(
        object["types"],
        json!({ "expected": "Int", "found": "U32" })
    );
    assert_eq!(object["message"]["params"], json!({}));
    assert_eq!(case.covered(object), "u");
    assert_eq!(object["fix"][0]["title"], "Cast the value to `Int`");
    assert_eq!(
        object["fix"][0]["edits"][0]["with"]["statements"],
        json!([]),
        "the edit replaces the body with one statement"
    );
}

#[test]
fn a_mismatch_between_a_string_and_an_int_offers_no_fix() {
    let case = Case::new("no-cast");
    case.write(
        "a.warp",
        &format!(
            "{ONE}\nfn bad(s: &String) -> Int {{\n    let p: String = s\n    one(1)\n    p.len\n}}\n"
        ),
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    let object = &objects[0];
    assert_eq!(
        object["types"],
        json!({ "expected": "String", "found": "&String" })
    );
    assert!(
        object.get("fix").is_none(),
        "§7 has no cast between a reference and its referent"
    );
}

#[test]
fn arithmetic_between_two_types_is_reported_at_the_right_operand() {
    let case = Case::new("arithmetic");
    case.write(
        "a.warp",
        "module a\n\nfn add(a: Int, b: U32) -> Int {\n    a + b\n}\n",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    let object = &objects[0];
    assert_eq!(
        object["types"],
        json!({ "expected": "Int", "found": "U32" })
    );
    assert_eq!(case.covered(object), "b");
    assert!(object.get("fix").is_some(), "§7 names this cast");
}

#[test]
fn a_condition_that_is_not_bool_is_reported_without_a_fix() {
    let case = Case::new("condition");
    case.write(
        "a.warp",
        "module a\n\nfn bad(x: Int) -> Int {\n    if x {\n        1\n    } else {\n        0\n    }\n}\n",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    let object = &objects[0];
    assert_eq!(
        object["types"],
        json!({ "expected": "Bool", "found": "Int" })
    );
    assert_eq!(case.covered(object), "x");
    assert!(object.get("fix").is_none(), "there is no `as Bool`");
}

#[test]
fn a_returned_value_is_checked_against_the_declared_type() {
    let case = Case::new("return");
    case.write(
        "a.warp",
        "module a\n\nfn bad(x: U32) -> Int {\n    return x\n}\n",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(
        objects[0]["types"],
        json!({ "expected": "Int", "found": "U32" })
    );
    assert_eq!(case.covered(&objects[0]), "x");
    assert!(objects[0].get("fix").is_some());
}

#[test]
fn a_bare_return_in_a_function_that_returns_a_value_is_the_unit_type() {
    let case = Case::new("bare-return");
    case.write("a.warp", "module a\n\nfn bad() -> Int {\n    return\n}\n");

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(
        objects[0]["types"],
        json!({ "expected": "Int", "found": "()" })
    );
    assert_eq!(case.covered(&objects[0]), "return");
}

#[test]
fn a_let_annotation_is_checked_against_its_initializer() {
    let case = Case::new("let");
    case.write(
        "a.warp",
        "module a\n\nfn bad(x: Int) -> () {\n    let n: U32 = x\n    ()\n}\n",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(
        objects[0]["types"],
        json!({ "expected": "U32", "found": "Int" })
    );
    assert_eq!(case.covered(&objects[0]), "x");
}

#[test]
fn a_declared_type_of_this_module_is_compared_and_two_of_them_are_nominally_different() {
    let case = Case::new("declared");
    case.write(
        "a.warp",
        "module a

type A {
    x: Int
}

type B {
    x: Int
}

fn f(a: A) -> B {
    a
}
",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(
        objects[0]["types"],
        json!({ "expected": "B", "found": "A" })
    );
    assert!(
        objects[0].get("fix").is_none(),
        "§7 has no cast between declared types"
    );
}

#[test]
fn a_type_name_this_module_does_not_declare_is_not_a_mismatch() {
    let case = Case::new("undeclared");
    case.write(
        "a.warp",
        "module a

fn main() -> Unit {
    ()
}
",
    );

    assert!(
        case.objects().is_empty(),
        "a name that denotes no type is E0102's condition; {:#?}",
        case.objects()
    );
}

#[test]
fn a_union_accepts_one_of_its_arms() {
    let case = Case::new("union");
    case.write(
        "a.warp",
        "module a\n\ntype Header {\n    magic: U32\n}\n\nerror BadMagic {\n    got: U32\n}\n\nfn check(h: Header) -> Header | BadMagic {\n    h\n}\n",
    );

    assert!(case.objects().is_empty(), "{:#?}", case.objects());
}

#[test]
fn a_generic_signature_is_not_compared() {
    let case = Case::new("generic");
    case.write(
        "a.warp",
        "module a\n\nfn id<T>(x: T) -> T {\n    x\n}\n\nfn use(x: Int) -> Int {\n    id(x)\n}\n",
    );

    assert!(case.objects().is_empty(), "{:#?}", case.objects());
}

#[test]
fn what_the_model_does_not_learn_is_not_a_diagnostic() {
    let case = Case::new("unknown");
    case.write(
        "a.warp",
        "module a\n\nfn unknown(x: Int) -> Int {\n    let pair = (1, 2)\n    let sum = pair.0 + pair.1\n    let n: U32 = 1\n    let m = other::f(x)\n    let g = x\n    g\n}\n",
    );

    assert!(case.objects().is_empty(), "{:#?}", case.objects());
}

#[test]
fn only_narrows_the_items_a_diagnostic_is_reported_for() {
    let case = Case::new("only");
    case.write(
        "a.warp",
        &format!("{ONE}\nfn bad(x: U32) -> Int {{\n    one(x)\n}}\n"),
    );

    let clean = case.answer(vec![case.id("one")]);
    assert!(clean.diagnostics.is_empty(), "{:?}", clean.diagnostics);

    let dirty = case.answer(vec![case.id("bad")]);
    assert_eq!(dirty.diagnostics.len(), 1, "{:?}", dirty.diagnostics);
}

#[test]
fn the_cast_fix_stops_the_diagnostic_it_is_offered_for() {
    let case = Case::new("fix");
    case.write(
        "a.warp",
        "module a\n\nfn add(a: Int, b: U32) -> Int {\n    a + b\n}\n",
    );

    let objects = case.objects();
    assert_eq!(objects.len(), 1, "{objects:#?}");
    let edits = objects[0]["fix"][0]["edits"].clone();

    let revision = Package::read(&case.root)
        .expect("the package reads")
        .revision();
    let request = crate::patch::request(&json!({ "revision": revision, "edits": edits }))
        .expect("a fix's edits are a §4 patch");
    let outcome = crate::patch::apply(&case.root, &request).expect("the case is writable");

    assert!(outcome.applied(), "{:?}", outcome.rejections);
    assert!(case.codes().is_empty(), "{:?}", case.codes());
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
        assert_eq!(object["code"], literals::OUT_OF_RANGE);
        assert_eq!(object["message"]["template"], literals::RANGE_TEMPLATE);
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
    let mut types: Vec<Value> = objects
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
