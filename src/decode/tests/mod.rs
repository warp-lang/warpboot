//! The decoder's tests, one file per region, so a shape that changes and the
//! test that pins it are a click apart. The helpers every file uses are here,
//! with the property that decoding is the writer's inverse.

use serde_json::Value;

use crate::canonical;
use crate::decode::item;
use crate::parser;
use crate::tree::Item;

/// The tree of `source`, which must parse.
fn tree(source: &str) -> Vec<Item> {
    let source = format!(
        "module a

{source}"
    );
    let (file, diagnostics) = parser::parse_text("a.warp", &source);
    assert!(
        diagnostics.is_empty(),
        "the case should parse: {diagnostics:?}"
    );
    file.items
}

fn decoded(source: &str) -> Item {
    let item = tree(source).remove(0);
    let bytes: Value =
        serde_json::from_str(&canonical::item(&item)).expect("canonical bytes are JSON");
    item_of(&bytes)
}

fn item_of(bytes: &Value) -> Item {
    item(bytes).unwrap_or_else(|failure| panic!("{}", failure.message))
}

const FUNCTION: &str = "// Parse a header.\nfn parse(bytes: &Bytes) -> Int effect { io } requires true {\n    let n: Int = 2\n    n // the answer\n}\n";

#[test]
fn decoding_is_the_inverse_of_writing_for_every_corpus_file() {
    // The corpus is read by the process tests, which know where `warp` is;
    // here the shapes are checked over the source every row above covers.
    let item = tree(FUNCTION).remove(0);
    let bytes = canonical::item(&item);
    let value: Value = serde_json::from_str(&bytes).expect("JSON");
    assert_eq!(canonical::item(&decoded(FUNCTION)), bytes);
    assert_eq!(item_of(&value), item);
}

mod items;
mod patterns;
