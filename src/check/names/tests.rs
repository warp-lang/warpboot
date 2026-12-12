//! What resolves, what does not, and what a refusal offers.

use std::fs;
use std::path::PathBuf;

use crate::package::Package;

use super::*;

/// A throwaway package: module path, file, and text.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "warpboot-names-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("the temp root is writable");
        Self { root }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the directory is writable");
        }
        fs::write(path, contents).expect("the file is writable");
    }

    /// Every diagnostic the package's items produce, as `code: params`.
    fn codes(&self) -> Vec<String> {
        self.found()
            .into_iter()
            .map(|found| match found {
                Found::File(diagnostic) => {
                    let params = diagnostic
                        .to_json()
                        .get("message")
                        .and_then(|message| message.get("params"))
                        .map(|params| params.to_string())
                        .unwrap_or_default();
                    format!("{}: {params}", diagnostic.code)
                }
                Found::Record(_) => crate::records::DISAGREES.to_owned(),
            })
            .collect()
    }

    fn found(&self) -> Vec<Found> {
        let package = Package::read(&self.root).expect("the package reads");
        let table = Table::of(std::slice::from_ref(&package));
        package
            .modules()
            .iter()
            .flat_map(|module| {
                module
                    .items
                    .iter()
                    .flat_map(|assigned| check(&table, &module.path, assigned))
            })
            .collect()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn an_item_of_the_same_module_resolves() {
    let tree = Tree::new("same-module");
    tree.write(
        "a.warp",
        "module a\n\nfn helper() -> Int {\n    1\n}\n\nfn caller() -> Int {\n    helper()\n}\n",
    );

    assert!(tree.codes().is_empty(), "{:?}", tree.codes());
}

#[test]
fn a_name_nothing_declares_is_unresolved() {
    let tree = Tree::new("unresolved");
    tree.write(
        "a.warp",
        "module a\n\nfn caller() -> Int {\n    missing()\n}\n",
    );

    let codes = tree.codes();
    assert_eq!(codes.len(), 1, "{codes:?}");
    assert!(codes[0].starts_with(UNRESOLVED), "{codes:?}");
    assert!(codes[0].contains("missing"), "{codes:?}");
}

#[test]
fn std_resolves_from_every_module() {
    let tree = Tree::new("std");
    tree.write(
        "a.warp",
        "module a\n\nfn greet() -> Int {\n    let bytes = std::bytes_of(&\"hi\")\n    std::stdout_write(&bytes)\n    0\n}\n",
    );

    assert!(tree.codes().is_empty(), "{:?}", tree.codes());
}

#[test]
fn std_declares_its_collections_and_its_error_cases() {
    let tree = Tree::new("std-types");
    tree.write(
        "a.warp",
        "module a

fn read(path: &String) -> Bytes | std::IoError {
    let names: List<String> = std::read_file(path)
    names
}
",
    );

    assert!(tree.codes().is_empty(), "{:?}", tree.codes());
}

#[test]
fn another_module_s_pub_item_resolves() {
    let tree = Tree::new("public");
    tree.write(
        "a.warp",
        "module a\n\nfn caller() -> Int {\n    b::helper()\n}\n",
    );
    tree.write("b.warp", "module b\n\npub fn helper() -> Int {\n    1\n}\n");

    assert!(tree.codes().is_empty(), "{:?}", tree.codes());
}

#[test]
fn another_module_s_private_item_is_refused_with_a_fix() {
    let tree = Tree::new("private");
    tree.write(
        "a.warp",
        "module a\n\nfn caller() -> Int {\n    b::secret()\n}\n",
    );
    tree.write("b.warp", "module b\n\nfn secret() -> Int {\n    1\n}\n");

    let found = tree.found();
    assert_eq!(found.len(), 1, "{found:?}");

    let Found::File(diagnostic) = &found[0] else {
        panic!("an item diagnostic");
    };
    assert_eq!(diagnostic.code, PRIVATE);
    assert_eq!(diagnostic.template, PRIVATE_TEMPLATE);

    let json = diagnostic.to_json();
    let fix = json
        .get("fix")
        .and_then(|fix| fix.as_array())
        .and_then(|fix| fix.first())
        .unwrap_or_else(|| panic!("a fix is offered: {json}"));
    let edit = &fix["edits"][0];
    assert_eq!(edit["replace"], "signature");
    assert_eq!(edit["with"]["public"], true);
}

#[test]
fn a_type_path_that_names_no_type_is_unresolved() {
    let tree = Tree::new("type");
    tree.write(
        "a.warp",
        "module a\n\nfn f(header: Missing) -> Int {\n    1\n}\n",
    );

    let codes = tree.codes();
    assert_eq!(codes.len(), 1, "{codes:?}");
    assert!(codes[0].starts_with(UNRESOLVED), "{codes:?}");
}

#[test]
fn a_binding_is_not_unresolved() {
    let tree = Tree::new("binding");
    tree.write(
        "a.warp",
        "module a\n\nfn f() -> Int {\n    let value = 2\n    value\n}\n",
    );

    assert!(tree.codes().is_empty(), "{:?}", tree.codes());
}

#[test]
fn a_type_parameter_is_not_unresolved() {
    let tree = Tree::new("parameter");
    tree.write(
        "a.warp",
        "module a\n\nfn f<T>(value: T) -> T {\n    value\n}\n",
    );

    assert!(tree.codes().is_empty(), "{:?}", tree.codes());
}

#[test]
fn a_pattern_naming_a_variant_resolves() {
    let tree = Tree::new("variant");
    tree.write(
        "a.warp",
        "module a\n\npub type Shape {\n    Circle { radius: Int }\n    Square { side: Int }\n}\n\nfn area(shape: Shape) -> Int {\n    match shape {\n        Circle { radius } => radius\n        Square { side } => side\n    }\n}\n",
    );

    assert!(tree.codes().is_empty(), "{:?}", tree.codes());
}

#[test]
fn a_pattern_naming_nothing_is_unresolved() {
    let tree = Tree::new("pattern");
    tree.write(
        "a.warp",
        "module a\n\nfn f(value: Int) -> Int {\n    match value {\n        Nothing { x } => x\n        _ => 0\n    }\n}\n",
    );

    let codes = tree.codes();
    assert!(
        codes.iter().any(|code| code.starts_with(UNRESOLVED)),
        "{codes:?}"
    );
}
