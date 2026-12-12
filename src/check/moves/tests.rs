//! The cases this unit is judged by, and the proof that its fixes are honest.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::check;
use crate::package::Package;
use crate::patch;

/// A throwaway package under the system temp directory.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let stem = format!(
            "warpboot-moves-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(stem);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        Tree { root }
    }

    fn write(&self, contents: &str) {
        fs::write(self.root.join("a.warp"), contents).expect("the file is writable");
    }

    fn objects(&self) -> Vec<Value> {
        let answer = check::run(&check::Request {
            roots: vec![self.root.clone()],
            only: Vec::new(),
        });

        answer
            .diagnostics
            .iter()
            .map(check::Found::to_json)
            .collect()
    }

    /// Every diagnostic, as its code and the text its span covers.
    ///
    /// The span is offsets into the printed form of the item the diagnostic names,
    /// so each is measured against that item's own text ([contract §6]).
    ///
    /// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
    fn spanned(&self) -> Vec<(String, String)> {
        let package = Package::read(&self.root).expect("the package reads");

        let mut texts = std::collections::BTreeMap::new();
        for module in package.modules() {
            for assigned in &module.items {
                let printed = crate::printer::item_with_spans(&assigned.item);
                texts.insert(assigned.id.clone(), printed.text().to_owned());
            }
        }

        self.objects()
            .iter()
            .map(|object| {
                let span = &object["span"];
                let from = span["from"].as_u64().expect("a span has a start") as usize;
                let to = span["to"].as_u64().expect("a span has an end") as usize;
                let item = object["item"]
                    .as_str()
                    .expect("an item diagnostic names one");
                (
                    object["code"].as_str().unwrap_or_default().to_owned(),
                    texts[item][from..to].to_owned(),
                )
            })
            .collect()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The diagnostic objects `source` produces, each with the text its span covers.
fn found(source: &str) -> Vec<(String, String)> {
    let tree = Tree::new("found");
    tree.write(source);
    tree.spanned()
}

/// What `source` produces once its first offered fix has been applied.
fn after_the_fix(source: &str) -> Vec<(String, String)> {
    let tree = Tree::new("fixed");
    tree.write(source);

    let edits = tree.objects()[0]["fix"][0]["edits"]
        .as_array()
        .expect("a fix carries edits")
        .clone();

    let revision = Package::read(&tree.root)
        .expect("the package reads")
        .revision();
    let request = patch::request(&json!({ "revision": revision, "edits": edits }))
        .expect("the fix's edits are a §4 patch");
    let outcome = patch::apply(&tree.root, &request).expect("the fix applies");
    assert!(outcome.applied(), "the fix's patch was refused");

    tree.spanned()
}

const MOVES: &str =
    "module a\n\nfn f(s: String) -> () {\n    let a = s\n    let b = s\n    ()\n}\n";

const PARTIAL: &str = "module a\n\ntype Header {\n    text: String\n}\n\nfn f(h: Header) -> () {\n    let a = h.text\n    ()\n}\n";

#[test]
fn a_second_use_of_a_moved_value_is_refused() {
    assert_eq!(
        found(MOVES),
        vec![("WARP-E0201".to_owned(), "s".to_owned())],
        "the second `s` is the use, and the first one moved it"
    );
}

#[test]
fn the_clone_fix_stops_the_code_firing() {
    assert_eq!(
        after_the_fix(MOVES),
        Vec::new(),
        "cloning the move leaves the place live for the use"
    );
}

#[test]
fn a_copy_is_not_a_move() {
    let copies = "module a\n\nfn f(n: Int) -> () {\n    let a = n\n    let b = n\n    ()\n}\n";

    assert_eq!(found(copies), Vec::new(), "Int is in §2's copyable column");
}

#[test]
fn a_reference_copies_because_it_owns_nothing() {
    let twice = "module a\n\nfn f(r: &String) -> () {\n    let a = r\n    let b = r\n    ()\n}\n";

    assert_eq!(
        found(twice),
        Vec::new(),
        "a reference copies (decision 0022), so nothing moved"
    );
}

#[test]
fn a_parameter_of_an_unbounded_type_moves() {
    let generic = "module a\n\nfn f<T>(t: T) -> () {\n    let a = t\n    let b = t\n    ()\n}\n";

    assert_eq!(
        found(generic),
        vec![("WARP-E0201".to_owned(), "t".to_owned())],
        "copying is not one of the operations an unbounded parameter has"
    );
}

#[test]
fn an_argument_moves_the_place_it_passes() {
    let passed = concat!(
        "module a\n\n",
        "fn g(t: String) -> () {\n    ()\n}\n\n",
        "fn f(s: String) -> () {\n    g(s)\n    g(s)\n}\n"
    );

    assert_eq!(
        found(passed),
        vec![("WARP-E0201".to_owned(), "s".to_owned())],
        "passing a movable value moves it"
    );
}

#[test]
fn a_field_moved_out_of_a_struct_is_refused() {
    assert_eq!(
        found(PARTIAL),
        vec![("WARP-E0202".to_owned(), "h.text".to_owned())],
        "there are no partial moves (model.md §2)"
    );
}

#[test]
fn the_field_clone_fix_stops_the_code_firing() {
    assert_eq!(
        after_the_fix(PARTIAL),
        Vec::new(),
        "clone(h.text) reads the field and leaves the value holding one"
    );
}

#[test]
fn a_field_of_a_field_is_refused_and_cloned_where_it_is_read() {
    let nested = concat!(
        "module a

",
        "type Inner {
    text: String
}

",
        "type Outer {
    inner: Inner
}

",
        "fn f(o: Outer) -> () {
    let a = o.inner.text
    let b = o.inner
    ()
}
"
    );

    assert_eq!(
        found(nested),
        vec![
            ("WARP-E0202".to_owned(), "o.inner.text".to_owned()),
            ("WARP-E0202".to_owned(), "o.inner".to_owned()),
        ],
        "a field through a field is still a field"
    );
}

#[test]
fn a_copyable_field_is_read_and_not_moved_out() {
    let read = concat!(
        "module a\n\n",
        "type Header {\n    magic: U32\n    text: String\n}\n\n",
        "fn f(h: Header) -> () {\n    let a = h.magic\n    let b = h.magic\n    ()\n}\n"
    );

    assert_eq!(found(read), Vec::new(), "a U32 copies out of the field");
}

#[test]
fn an_assignment_makes_a_place_live_again() {
    let assigned = concat!(
        "module a\n\n",
        "fn f(u: String, v: String) -> () {\n    let mut s = u\n    let a = s\n",
        "    s = v\n    let b = s\n    ()\n}\n"
    );

    assert_eq!(found(assigned), Vec::new(), "`s = v` gives `s` a value");
}

#[test]
fn a_borrow_of_a_moved_place_is_refused() {
    let borrowed =
        "module a\n\nfn f(s: String) -> () {\n    let a = s\n    let r = &s\n    ()\n}\n";

    assert_eq!(
        found(borrowed),
        vec![("WARP-E0201".to_owned(), "s".to_owned())],
        "reading a place that was moved is a use of it"
    );
}

#[test]
fn a_place_moved_in_one_arm_is_moved_after_the_branch() {
    let branches = concat!(
        "module a\n\n",
        "fn f(s: String, taken: Bool) -> () {\n",
        "    if taken {\n        let a = s\n    }\n    let b = s\n    ()\n}\n"
    );

    assert_eq!(
        found(branches),
        vec![("WARP-E0201".to_owned(), "s".to_owned())],
        "one path into the use has moved it"
    );
    assert_eq!(
        after_the_fix(branches),
        Vec::new(),
        "the node the fix edits is inside the branch's block"
    );
}

#[test]
fn a_place_moved_in_a_loop_body_is_moved_after_the_loop() {
    let looped = concat!(
        "module a\n\n",
        "fn f(s: String, go: Bool) -> () {\n    let mut go = go\n",
        "    while go {\n        let a = s\n        go = false\n    }\n",
        "    let b = s\n    ()\n}\n"
    );

    assert_eq!(
        found(looped),
        vec![("WARP-E0201".to_owned(), "s".to_owned())],
        "the body moves it, and the code after the loop follows one iteration"
    );
    assert_eq!(
        after_the_fix(looped),
        Vec::new(),
        "cloning in the body leaves the place live after the loop"
    );
}

#[test]
fn code_after_a_return_is_not_walked() {
    let unreachable = concat!(
        "module a\n\n",
        "fn f(s: String) -> () {\n    let a = s\n    return ()\n    let b = s\n}\n"
    );

    assert_eq!(
        found(unreachable),
        Vec::new(),
        "the path ends at the return, so the statement after it never runs"
    );
}

#[test]
fn only_narrows_the_items_the_pass_reports_in() {
    let tree = Tree::new("only");
    tree.write(MOVES);

    let package = Package::read(&tree.root).expect("the package reads");
    let id = package.modules()[0].items[0].id.clone();

    let asked = check::run(&check::Request {
        roots: vec![tree.root.clone()],
        only: vec![id],
    });
    assert_eq!(asked.diagnostics.len(), 1);

    let none = check::run(&check::Request {
        roots: vec![tree.root.clone()],
        only: vec!["w1:00000000000000000000000000".to_owned()],
    });
    assert!(none.diagnostics.is_empty(), "no item was asked about");
}
