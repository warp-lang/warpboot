//! Comparing a case's diagnostics with its `expected.json`, as [corpus.md] §4.
//!
//! Both sides are sorted by `(item, span.from, span.to, code)` and compared
//! field by field, and the first field that differs is named, so a failing run
//! says which case broke and where without a diff viewer. An item-spanned object
//! is compared like any other: its `item` and `span.item` are fields, so a wrong
//! ID is named rather than reported as a whole-object difference.
//!
//! [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md

use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};

/// Compares one case's output with its `expected.json`, if it has one.
pub(super) fn compare(case: &Path, actual: &[Value]) -> io::Result<Option<String>> {
    let expected = case.join("expected.json");

    if !expected.is_file() {
        return Ok(if actual.is_empty() {
            None
        } else {
            first_difference(&json!([]), &json!(actual))
        });
    }

    let text = fs::read_to_string(&expected)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| io::Error::other(format!("{}: {error}", shown(&expected))))?;
    let Some(list) = value.get("diagnostics") else {
        return Err(io::Error::other(format!(
            "{}: no `diagnostics` array",
            shown(&expected)
        )));
    };

    let mut list = list.clone();
    match list.as_array_mut() {
        Some(items) => {
            sort(items);
            Ok(first_difference(
                &Value::Array(items.clone()),
                &json!(actual),
            ))
        }
        None => Err(io::Error::other(format!(
            "{}: `diagnostics` is not an array",
            shown(&expected)
        ))),
    }
}

/// The first field where `expected` and `actual` disagree, named by its path.
fn first_difference(expected: &Value, actual: &Value) -> Option<String> {
    walk("diagnostics", expected, actual)
}

fn walk(path: &str, expected: &Value, actual: &Value) -> Option<String> {
    match (expected, actual) {
        (Value::Array(expected), Value::Array(actual)) => {
            if expected.len() != actual.len() {
                return Some(format!(
                    "{path}: expected {} entries, got {}",
                    expected.len(),
                    actual.len()
                ));
            }

            for (index, (expected, actual)) in expected.iter().zip(actual).enumerate() {
                if let Some(difference) = walk(&format!("{path}[{index}]"), expected, actual) {
                    return Some(difference);
                }
            }

            None
        }
        (Value::Object(expected), Value::Object(actual)) => {
            let mut keys: Vec<&String> = expected.keys().collect();
            keys.extend(actual.keys().filter(|key| !expected.contains_key(*key)));

            for key in keys {
                let at = format!("{path}.{key}");
                match (expected.get(key), actual.get(key)) {
                    (Some(expected), Some(actual)) => {
                        if let Some(difference) = walk(&at, expected, actual) {
                            return Some(difference);
                        }
                    }
                    (Some(expected), None) => {
                        return Some(format!("{at}: expected {}, got nothing", short(expected)));
                    }
                    (None, Some(actual)) => {
                        return Some(format!("{at}: expected nothing, got {}", short(actual)));
                    }
                    (None, None) => {}
                }
            }

            None
        }
        _ if expected == actual => None,
        _ => Some(format!(
            "{path}: expected {}, got {}",
            short(expected),
            short(actual)
        )),
    }
}

/// A value on one line, so a mismatch stays a line in a terminal.
fn short(value: &Value) -> String {
    value.to_string()
}

/// Sorts diagnostics by `(item, span.from, span.to, code)` (§4).
pub(super) fn sort(diagnostics: &mut [Value]) {
    diagnostics.sort_by_key(key);
}

fn key(diagnostic: &Value) -> (String, u64, u64, String) {
    let item = diagnostic
        .get("item")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let span = diagnostic.get("span");
    let from = span
        .and_then(|span| span.get("from"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let to = span
        .and_then(|span| span.get("to"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let code = diagnostic
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();

    (item, from, to, code)
}

pub(super) fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::Diagnostic;
    use std::path::PathBuf;

    /// The ID a case's text derives for its first item.
    const ID: &str = "w1:7k3q9r2mx8tb0c4vdh5n6s1pa";
    /// A different ID, so an object naming it differs in exactly one field.
    const OTHER: &str = "w1:9f2m1xqke7v0cdtp8rz5n3bau";

    /// A throwaway case directory holding an `expected.json`.
    struct Case {
        root: PathBuf,
    }

    impl Case {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "warpboot-corpus-compare-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("the temp case is writable");
            Self { root }
        }

        fn expect(&self, diagnostics: &Value) {
            let expected = json!({ "diagnostics": diagnostics });
            fs::write(self.root.join("expected.json"), expected.to_string())
                .expect("the expected file is writable");
        }
    }

    impl Drop for Case {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// The item-spanned object the checker would answer with, as §6 writes it.
    fn item(id: &str) -> Value {
        Diagnostic::in_item("WARP-E0304", "private-item", id, 0, 3).to_json()
    }

    #[test]
    fn an_item_spanned_object_matches_exactly() {
        let case = Case::new("match");
        case.expect(&json!([item(ID)]));

        assert_eq!(
            compare(&case.root, &[item(ID)]).expect("the case reads"),
            None
        );
    }

    #[test]
    fn an_item_that_differs_is_named() {
        let case = Case::new("item");
        case.expect(&json!([item(OTHER)]));

        assert_eq!(
            compare(&case.root, &[item(ID)]).expect("the case reads"),
            Some(format!(
                "diagnostics[0].item: expected \"{OTHER}\", got \"{ID}\""
            ))
        );
    }

    #[test]
    fn an_item_span_that_differs_is_named() {
        let case = Case::new("span-item");
        let mut expected = item(ID);
        expected["span"]["item"] = json!(OTHER);
        case.expect(&json!([expected]));

        assert_eq!(
            compare(&case.root, &[item(ID)]).expect("the case reads"),
            Some(format!(
                "diagnostics[0].span.item: expected \"{OTHER}\", got \"{ID}\""
            ))
        );
    }

    #[test]
    fn an_item_diagnostic_sorts_by_its_item_then_its_span() {
        let mut diagnostics = vec![item(OTHER), item(ID)];
        sort(&mut diagnostics);

        assert_eq!(diagnostics[0]["item"], ID);
        assert_eq!(diagnostics[1]["item"], OTHER);
    }
}
