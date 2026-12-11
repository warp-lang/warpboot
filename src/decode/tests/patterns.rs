//! §6's tests: the path a case pattern names.

use serde_json::Value;

use super::{item_of, tree};
use crate::canonical;
use crate::decode::MALFORMED;

#[test]
fn a_case_pattern_decodes_to_the_path_it_was_written_with() {
    let item = tree(
        "fn f() -> Int {
    match p {
        std::IoError => 0
        Missing { got } => 1
    }
}
",
    )
    .remove(0);
    let bytes: Value = serde_json::from_str(&canonical::item(&item)).expect("JSON");
    assert_eq!(item_of(&bytes), item);

    // The old spelling, a variant with a bare `name`, is not the shape §7
    // gives the node, so it is refused rather than read as a path of one.
    let mut renamed = bytes.clone();
    let pattern = &mut renamed["body"]["value"]["arms"][0]["pattern"];
    pattern["name"] = pattern["path"].clone();
    pattern.as_object_mut().expect("an object").remove("path");

    let failure = match crate::decode::item(&renamed) {
        Err(failure) => failure,
        Ok(_) => panic!("a variant named the old way is not a node"),
    };
    assert_eq!(failure.code, MALFORMED, "{}", failure.message);
}
