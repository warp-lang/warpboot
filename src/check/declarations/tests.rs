//! `E0301` and `E0302` against whole packages: what each condition reports, at
//! which item, over which bytes of that item's printed form.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::package::Package;
use crate::printer;
use crate::tree::Item;

use super::check;

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A throwaway package under the system temp directory.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        // A name is not enough: two tests may hand the same one to a helper, and
        // tests run in one process.
        let at = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "warpboot-declarations-{name}-{}-{at}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("the temp root is writable");
        Self { root }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().expect("a file has a directory"))
            .expect("the file's directory is writable");
        std::fs::write(path, contents).expect("the file is writable");
    }

    fn package(&self) -> Package {
        Package::read(&self.root).expect("the package reads")
    }

    /// Every diagnostic, as its code, the item it names, and the text of the
    /// span inside that item's printed form.
    fn found(&self) -> Vec<(String, String, String)> {
        self.found_in(&[])
    }

    /// The same, for a request naming `only` those items.
    fn found_in(&self, only: &[&str]) -> Vec<(String, String, String)> {
        let package = self.package();
        let mut found = Vec::new();
        let only: BTreeSet<&str> = only.iter().copied().collect();

        for diagnostic in check(&package, &only) {
            let id = diagnostic
                .span
                .item_id()
                .unwrap_or_else(|| panic!("{} has no item span", diagnostic.code))
                .to_owned();
            let (_, assigned) = package.item(&id).expect("the span names a checked item");
            let printed = printer::item_with_spans(&assigned.item);
            let text = printed.text()[diagnostic.span.from()..diagnostic.span.to()].to_owned();

            found.push((
                diagnostic.code.to_owned(),
                assigned.item.name().to_owned(),
                text,
            ));
        }

        found.sort();
        found
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Every finding in a package of one file.
fn found(name: &str, source: &str) -> Vec<(String, String, String)> {
    let tree = Tree::new(name);
    tree.write("a.warp", source);
    tree.found()
}

/// A finding, as the tests compare them.
fn at(code: &str, item: &str, text: &str) -> (String, String, String) {
    (code.to_owned(), item.to_owned(), text.to_owned())
}

#[test]
fn a_type_that_contains_itself_is_recursive() {
    assert_eq!(
        found("self", "module a\n\ntype Node {\n    next: Node\n}\n"),
        [at("WARP-E0301", "Node", "Node")]
    );
}

#[test]
fn a_list_map_or_reference_between_is_indirection() {
    for (name, source) in [
        ("list", "module a\n\ntype Node {\n    next: List<Node>\n}\n"),
        (
            "map",
            "module a\n\ntype Node {\n    next: Map<U32, Node>\n}\n",
        ),
        ("reference", "module a\n\ntype Node {\n    next: &Node\n}\n"),
        (
            "exclusive",
            "module a\n\ntype Node {\n    next: &mut Node\n}\n",
        ),
    ] {
        assert_eq!(found(name, source), [], "{name}");
    }
}

#[test]
fn a_type_reached_through_another_is_reported_at_both() {
    assert_eq!(
        found(
            "mutual",
            "module a\n\ntype A {\n    b: B\n}\n\ntype B {\n    a: A\n}\n"
        ),
        [at("WARP-E0301", "A", "B"), at("WARP-E0301", "B", "A")]
    );
}

#[test]
fn a_tuple_or_variant_field_does_not_hide_a_cycle() {
    assert_eq!(
        found("tuple", "module a\n\ntype T {\n    p: (T, U32)\n}\n"),
        [at("WARP-E0301", "T", "(T, U32)")]
    );

    assert_eq!(
        found(
            "variant",
            "module a\n\ntype T {\n    Here { next: T }\n    There\n}\n"
        ),
        [at("WARP-E0301", "T", "T")]
    );
}

#[test]
fn recursion_through_a_generic_parameter_is_legal() {
    assert_eq!(
        found(
            "generic",
            "module a\n\ntype Node {\n    next: Box<Node>\n}\n\ntype Box<A> {\n    a: A\n}\n"
        ),
        []
    );
}

#[test]
fn a_function_type_is_not_containment() {
    assert_eq!(
        found(
            "function",
            "module a\n\ntype T {\n    cb: fn(T) -> Int\n}\n"
        ),
        []
    );
}

#[test]
fn a_hashable_declared_key_is_accepted() {
    assert_eq!(
        found(
            "accepted",
            "module a\n\ntype Point {\n    x: U32\n    y: U32\n}\n\ntype Table {\n    m: Map<Point, U32>\n}\n"
        ),
        []
    );
}

/// `String` and `Bytes` are §2's primitives, and §6 makes every primitive
/// hashable — whatever `warpboot#82`'s example says.
#[test]
fn a_bytes_field_still_hashes() {
    assert_eq!(
        found(
            "bytes",
            "module a\n\ntype Bag {\n    b: Bytes\n}\n\ntype Table {\n    m: Map<Bag, U32>\n}\n"
        ),
        []
    );
}

#[test]
fn a_key_with_a_function_field_is_unhashable() {
    assert_eq!(
        found(
            "function-key",
            "module a\n\ntype Bag {\n    cb: fn(Int) -> Int\n}\n\ntype Table {\n    m: Map<Bag, U32>\n}\n"
        ),
        [at("WARP-E0302", "Table", "Bag")]
    );
}

#[test]
fn a_parameter_key_is_refused_at_the_type_item() {
    assert_eq!(
        found(
            "parameter",
            "module a\n\ntype Cache<K, V> {\n    entries: Map<K, V>\n}\n"
        ),
        [at("WARP-E0302", "Cache", "K")]
    );
}

#[test]
fn a_parameter_key_in_a_signature_is_refused_at_the_function() {
    assert_eq!(
        found(
            "signature",
            "module a\n\nfn cache<K>(m: Map<K, U32>) -> U32 {\n    1\n}\n"
        ),
        [at("WARP-E0302", "cache", "K")]
    );
}

#[test]
fn a_parameter_in_value_position_is_not_a_key() {
    assert_eq!(
        found(
            "value",
            "module a\n\ntype Table<V> {\n    m: Map<String, V>\n}\n"
        ),
        []
    );
}

#[test]
fn a_parameter_typed_field_makes_the_declared_type_unhashable() {
    assert_eq!(
        found(
            "param-field",
            "module a\n\ntype Bag<T> {\n    t: T\n}\n\ntype Table {\n    m: Map<Bag<U32>, U32>\n}\n"
        ),
        [at("WARP-E0302", "Table", "Bag<U32>")]
    );
}

#[test]
fn a_key_section_six_does_not_classify_is_not_reported() {
    for (name, key) in [
        ("tuple", "(U32, U32)"),
        ("unit", "()"),
        ("list", "List<U32>"),
        ("map", "Map<U32, U32>"),
        ("reference", "&U32"),
        ("union", "U32 | Int"),
    ] {
        assert_eq!(
            found(
                name,
                &format!("module a\n\ntype Table {{\n    m: Map<{key}, U32>\n}}\n")
            ),
            [],
            "{name}"
        );
    }
}

#[test]
fn only_the_map_that_writes_the_bad_key_is_reported() {
    assert_eq!(
        found(
            "one-condition",
            "module a\n\ntype Bag<K> {\n    k: K\n}\n\ntype One {\n    m: Map<Bag<U32>, U32>\n}\n\ntype Two {\n    m: List<Map<Bag<U32>, U32> >\n}\n"
        ),
        [
            at("WARP-E0302", "One", "Bag<U32>"),
            at("WARP-E0302", "Two", "Bag<U32>"),
        ]
    );
}

#[test]
fn an_error_item_and_a_constant_are_checked_too() {
    assert_eq!(
        found(
            "error",
            "module a\n\ntype Bag {\n    cb: fn(Int) -> Int\n}\n\nerror Bad {\n    m: Map<Bag, U32>\n}\n"
        ),
        [at("WARP-E0302", "Bad", "Bag")]
    );

    assert_eq!(
        found(
            "constant",
            "module a\n\ntype Bag {\n    cb: fn(Int) -> Int\n}\n\nconst bad: Map<Bag, U32> = 1\n"
        ),
        [at("WARP-E0302", "bad", "Bag")]
    );
}

#[test]
fn a_recursive_type_is_recursive_and_not_also_unhashable() {
    let tree = Tree::new("recursive-key");
    tree.write(
        "a.warp",
        "module a\n\ntype Node {\n    next: Node\n}\n\ntype Table {\n    m: Map<Node, U32>\n}\n",
    );

    assert_eq!(tree.found(), [at("WARP-E0301", "Node", "Node")]);
}

#[test]
fn a_type_in_another_module_is_found_by_its_path() {
    let tree = Tree::new("modules");
    tree.write("a.warp", "module a\n\ntype Bag<K> {\n    k: K\n}\n");
    tree.write(
        "b.warp",
        "module b\n\ntype Table {\n    m: Map<a::Bag<U32>, U32>\n}\n",
    );

    assert_eq!(tree.found(), [at("WARP-E0302", "Table", "a::Bag<U32>")]);
}

#[test]
fn a_bare_name_does_not_reach_another_module() {
    let tree = Tree::new("bare");
    tree.write("a.warp", "module a\n\ntype Bag<K> {\n    k: K\n}\n");
    tree.write(
        "b.warp",
        "module b\n\ntype Table {\n    m: Map<Bag<U32>, U32>\n}\n",
    );

    assert_eq!(
        tree.found(),
        [],
        "a bare name names nothing in b, so no key type was resolved"
    );
}

#[test]
fn every_span_is_a_range_of_the_item_it_names() {
    let tree = Tree::new("span");
    tree.write("a.warp", "module a\n\ntype Node {\n    next: Node\n}\n");

    let package = tree.package();
    let assigned = &package.modules()[0].items[0];
    let printed = printer::item_with_spans(&assigned.item);
    assert!(matches!(assigned.item, Item::Type(_)));

    for diagnostic in check(&package, &BTreeSet::new()) {
        assert_eq!(diagnostic.span.item_id(), Some(assigned.id.as_str()));
        assert!(
            diagnostic.span.from() < diagnostic.span.to()
                && diagnostic.span.to() <= printed.text().len(),
            "{diagnostic:?}"
        );
        assert_eq!(
            &printed.text()[diagnostic.span.from()..diagnostic.span.to()],
            "Node"
        );
    }
}

#[test]
fn only_narrows_a_declaration_diagnostic_to_the_items_it_names() {
    let tree = Tree::new("only");
    tree.write(
        "a.warp",
        "module a\n\ntype Node {\n    next: Node\n}\n\ntype Clean {\n    x: U32\n}\n",
    );

    let package = tree.package();
    let id = |name: &str| {
        package.modules()[0]
            .items
            .iter()
            .find(|assigned| assigned.item.name() == name)
            .map(|assigned| assigned.id.clone())
            .expect("the item")
    };

    let clean = id("Clean");
    let node = id("Node");

    let only: BTreeSet<&str> = [clean.as_str()].into();
    assert_eq!(check(&package, &only), [], "the clean item has no finding");

    let only: BTreeSet<&str> = [node.as_str()].into();
    assert_eq!(check(&package, &only).len(), 1, "the recursive item does");
}
