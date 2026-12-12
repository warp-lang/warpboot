//! What a pattern proves about the value it matches (§6, §7).

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::check::{self, Request};
use crate::package::Package;

/// A throwaway package under the system temp directory.
struct Case {
    root: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("warpboot-patterns-{name}-{}", std::process::id()));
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

    fn objects(&self) -> Vec<Value> {
        check::run(&Request {
            roots: vec![self.root.clone()],
            only: Vec::new(),
        })
        .diagnostics
        .iter()
        .map(|found| found.to_json())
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
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_literal_pattern_of_another_type_is_a_mismatch_at_the_literal() {
    let case = Case::new("literal");
    case.write(
        "a.warp",
        "module a

fn describe(code: Int) -> Int {
    match code {
        \"zero\" => 0
        _ => 1
    }
}
",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    let object = &objects[0];
    assert_eq!(object["code"], "WARP-E0101");
    assert_eq!(object["message"]["template"], "type-mismatch");
    assert_eq!(
        object["types"],
        json!({ "expected": "Int", "found": "&String" })
    );
    assert_eq!(case.covered(object), "\"zero\"", "the literal, not the arm");
    assert!(
        object.get("fix").is_none(),
        "a pattern writes no cast to insert"
    );
}

#[test]
fn an_integer_pattern_takes_the_scrutinees_type() {
    let case = Case::new("integer");
    case.write(
        "a.warp",
        "module a

fn size(code: U32) -> Int {
    match code {
        0 => 0
        _ => 1
    }
}
",
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}

#[test]
fn an_integer_pattern_over_a_float_scrutinee_is_an_int_and_a_mismatch() {
    let case = Case::new("float");
    case.write(
        "a.warp",
        "module a

fn size(value: F64) -> Int {
    match value {
        0 => 0
        _ => 1
    }
}
",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(
        objects[0]["types"],
        json!({ "expected": "F64", "found": "Int" })
    );
    assert_eq!(case.covered(&objects[0]), "0");
}

/// A library whose `Shape` carries a `Point`, and two functions that want one.
const SHAPE: &str = "module a

type Point {
    x: Int
    y: Int
}

type Shape {
    Dot { at: Point }
}

fn borrow(place: &Point) -> Int {
    place.x
}

fn own(place: Point) -> Int {
    place.x
}
";

#[test]
fn a_binding_of_a_reference_scrutinee_is_a_reference_to_the_field() {
    let case = Case::new("binding");
    case.write(
        "a.warp",
        &format!(
            "{SHAPE}
fn area(shape: &Shape) -> Int {{
    match shape {{
        Dot {{ at }} => borrow(at)
    }}
}}
"
        ),
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}

#[test]
fn a_binding_of_a_reference_scrutinee_is_not_the_field_itself() {
    let case = Case::new("binding-wrong");
    case.write(
        "a.warp",
        &format!(
            "{SHAPE}
fn area(shape: &Shape) -> Int {{
    match shape {{
        Dot {{ at }} => own(at)
    }}
}}
"
        ),
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(
        objects[0]["types"],
        json!({ "expected": "Point", "found": "&Point" })
    );
    assert_eq!(
        case.covered(&objects[0]),
        "at",
        "the argument, not the call"
    );
}

#[test]
fn a_copyable_field_under_a_reference_binds_a_reference_too() {
    let case = Case::new("copyable");
    case.write(
        "a.warp",
        "module a

type Header {
    magic: U32
}

fn read(magic: &U32) -> Int {
    *magic as Int
}

fn peek(header: &Header) -> Int {
    match header {
        Header { magic } => read(magic)
    }
}
",
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}

#[test]
fn the_member_a_pattern_names_types_the_arm() {
    let case = Case::new("union");
    case.write(
        "a.warp",
        "module a

type Header {
    magic: U32
    len: U32
}

error BadMagic {
    got: U32
}

fn check(header: Header) -> Header | BadMagic {
    header
}

fn read(header: Header) -> Int {
    match check(header) {
        BadMagic { got } => {
            let number: U32 = got
            0
        }
        Header {
            magic
            len
        } => {
            let size: U32 = len
            1
        }
    }
}
",
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}

#[test]
fn a_tuple_pattern_is_typed_member_by_member() {
    let case = Case::new("tuple");
    case.write(
        "a.warp",
        "module a

fn place(pair: (Int, Int)) -> Int {
    match pair {
        (0, 0) => 0
        (x, y) => {
            let first: Int = x
            let second: Int = y
            1
        }
    }
}
",
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}

#[test]
fn a_tuple_pattern_member_of_another_type_is_a_mismatch_at_that_member() {
    let case = Case::new("tuple-member");
    case.write(
        "a.warp",
        "module a

fn place(pair: (Int, Int)) -> Int {
    match pair {
        (true, 0) => 0
        _ => 1
    }
}
",
    );

    let objects = case.objects();

    assert_eq!(objects.len(), 1, "{objects:#?}");
    assert_eq!(
        objects[0]["types"],
        json!({ "expected": "Int", "found": "Bool" })
    );
    assert_eq!(case.covered(&objects[0]), "true");
}

#[test]
fn a_for_binding_over_a_list_is_a_borrow_of_the_element() {
    let case = Case::new("list");
    case.write(
        "a.warp",
        "module a

fn count(values: &List<Int>) -> Int {
    let mut total = 0
    for value in values {
        let item: &Int = value
        total = total + *value
    }
    total
}
",
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}

#[test]
fn a_for_binding_over_a_map_is_the_borrowed_pair() {
    let case = Case::new("map");
    case.write(
        "a.warp",
        "module a

fn count(entries: &Map<String, Int>) -> Int {
    let mut total = 0
    for (name, value) in entries {
        let key: &String = name
        let item: &Int = value
        total = total + *value
    }
    total
}
",
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}

#[test]
fn a_field_the_variant_does_not_have_is_silent_until_its_code_exists() {
    let case = Case::new("unknown-field");
    case.write(
        "a.warp",
        "module a

type Shape {
    Dot { at: Int }
}

fn area(shape: &Shape) -> Int {
    match shape {
        Dot { away } => 0
    }
}
",
    );

    let objects = case.objects();

    assert!(
        objects.is_empty(),
        "the code for a field a variant lacks is warp#172's: {objects:#?}"
    );
}

#[test]
fn an_exclusive_scrutinee_binds_a_name_the_model_does_not_type() {
    let case = Case::new("exclusive");
    case.write(
        "a.warp",
        "module a

type Point {
    x: Int
}

type Shape {
    Dot { at: Point }
}

fn area(shape: &mut Shape) -> Int {
    match shape {
        Dot { at } => {
            let place: Int = at
            1
        }
    }
}
",
    );

    let objects = case.objects();

    assert!(
        objects.is_empty(),
        "§6 does not say whether the binding is `&mut Point` or `&Point`: {objects:#?}"
    );
}

#[test]
fn a_case_the_module_does_not_declare_still_binds_the_names_it_writes() {
    let case = Case::new("another-module");
    case.write(
        "a.warp",
        "module a

const path: U32 = 1

fn want(name: &String) -> Int {
    1
}

fn read(written: std::IoError) -> Int {
    match written {
        std::IoError { path } => want(path)
    }
}
",
    );

    let objects = case.objects();

    assert!(
        objects.is_empty(),
        "`path` is the pattern's binding, not the constant of the same name: {objects:#?}"
    );
}

#[test]
fn a_generic_declarations_arguments_replace_its_parameters() {
    let case = Case::new("generic");
    case.write(
        "a.warp",
        "module a

type Pair<A> {
    first: A
    second: A
}

fn read(pair: &Pair<U32>) -> Int {
    match pair {
        Pair { first } => {
            let number: &U32 = first
            1
        }
    }
}
",
    );

    let objects = case.objects();

    assert!(objects.is_empty(), "{objects:#?}");
}
