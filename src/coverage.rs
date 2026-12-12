//! Whether every catalogued code of the four classes has a case.
//!
//! Milestone 6 exits when every `1xxx`, `2xxx`, `3xxx`, and `4xxx` code in
//! [diagnostics.md] §3 has a case whose expected objects match exactly
//! ([roadmap.md] §3.3). The catalog is [diagnostics.md] §3's machine-readable
//! form, `docs/diagnostics.json`, which `warp`'s own CI checks against the table;
//! a case covers the codes its `expected.json` names, and only those
//! ([corpus.md] §3) — so a case that produces several codes counts for each, and
//! a case's name counts for nothing, whatever it starts with ([corpus.md] §7).
//!
//! The catalog is not in every pinned specification: `docs/diagnostics.json`
//! arrived after the commit most compilers implement, and a pin that predates it
//! cannot be asked this question. That is a skip, printed with the file it looked
//! for, never a pass.
//!
//! [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [roadmap.md]: https://github.com/warp-lang/warp/blob/main/docs/roadmap.md

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::Value;

use crate::corpus;

/// The classes milestone 6 exits on: `1xxx`, `2xxx`, `3xxx`, and `4xxx`.
pub const CLASSES: [u32; 4] = [1, 2, 3, 4];

/// One catalogued code and the template it carries.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Code {
    /// The code itself, `WARP-E0101` and so on.
    pub code: String,
    /// The template whose name appears in `message.template`.
    pub template: String,
}

/// What the check found.
#[derive(Debug)]
pub struct Report {
    /// Why there is nothing to compare, when the pinned specification does not
    /// carry the catalog.
    pub skipped: Option<String>,
    /// Every code of the four classes, in code order.
    pub catalogued: Vec<Code>,
    /// The catalogued codes no case under `tests/` names.
    pub missing: Vec<Code>,
}

impl Report {
    /// How many of the catalogued codes have a case.
    pub fn covered(&self) -> usize {
        self.catalogued.len() - self.missing.len()
    }

    /// Whether every code of the four classes has a case.
    pub fn passes(&self) -> bool {
        self.missing.is_empty()
    }

    /// The answer as a client reads it: one line per code with no case, then the
    /// count, or the reason nothing was compared.
    pub fn to_text(&self) -> String {
        if let Some(reason) = &self.skipped {
            return format!("skipped: {reason}");
        }

        let mut lines: Vec<String> = self
            .missing
            .iter()
            .map(|code| format!("{} {}: no case under tests/", code.code, code.template))
            .collect();

        lines.push(format!(
            "{} of {} codes in classes 1-4 have a case",
            self.covered(),
            self.catalogued.len()
        ));

        lines.join("\n")
    }
}

/// Checks the specification at `spec` — a checkout of the pinned commit — for a
/// case for every catalogued code of the four classes.
///
/// `Err` is a specification this cannot be asked of: a catalog that is not the
/// catalog, a case with no `diagnostics` array, a tree with no `tests/`.
pub fn run(spec: &Path) -> io::Result<Report> {
    let catalog = spec.join("docs").join("diagnostics.json");

    if !catalog.is_file() {
        return Ok(Report {
            skipped: Some(format!(
                "{} is absent, so the pinned specification does not carry the catalog and no code can be enumerated",
                shown(&catalog)
            )),
            catalogued: Vec::new(),
            missing: Vec::new(),
        });
    }

    let catalogued = catalogued(&catalog)?;
    let covered = covered(&spec.join("tests"))?;
    let missing = catalogued
        .iter()
        .filter(|code| !covered.contains(&code.code))
        .cloned()
        .collect();

    Ok(Report {
        skipped: None,
        catalogued,
        missing,
    })
}

/// The catalog's codes of the four classes, in code order.
fn catalogued(path: &Path) -> io::Result<Vec<Code>> {
    let text = fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| io::Error::other(format!("{}: {error}", shown(path))))?;
    let Some(entries) = value.get("codes").and_then(Value::as_array) else {
        return Err(io::Error::other(format!(
            "{}: no `codes` array",
            shown(path)
        )));
    };

    let mut codes = Vec::new();

    for entry in entries {
        let code = string(entry, "code", path)?;
        let template = string(entry, "template", path)?;
        let Some(class) = class_of(&code) else {
            return Err(io::Error::other(format!(
                "{}: `{code}` is not `WARP-<W|E|N><four digits>`",
                shown(path)
            )));
        };

        if CLASSES.contains(&class) {
            codes.push(Code { code, template });
        }
    }

    codes.sort();
    Ok(codes)
}

/// One required string field of a catalog entry.
fn string(entry: &Value, field: &str, path: &Path) -> io::Result<String> {
    entry
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            io::Error::other(format!("{}: an entry has no `{field}` string", shown(path)))
        })
}

/// A code's class: the first digit of its number ([diagnostics.md] §2).
///
/// The number is four digits, so `0101` is `1xxx` and `0001` is `0xxx`; the
/// class is `0101 / 100`, which reads the padding the way §2's table does.
fn class_of(code: &str) -> Option<u32> {
    let (prefix, number) = code.split_once('-')?;

    if prefix != "WARP" {
        return None;
    }

    let mut chars = number.chars();
    let letter = chars.next()?;
    let digits: String = chars.collect();

    if !matches!(letter, 'W' | 'E' | 'N')
        || digits.len() != 4
        || !digits.chars().all(|digit| digit.is_ascii_digit())
    {
        return None;
    }

    Some(digits.parse::<u32>().ok()? / 100)
}

/// Every code a case under `tests` names in its `expected.json`.
fn covered(tests: &Path) -> io::Result<BTreeSet<String>> {
    if !tests.is_dir() {
        return Err(io::Error::other(format!(
            "{}: no corpus to read cases from",
            shown(tests)
        )));
    }

    let mut covered = BTreeSet::new();

    for case in corpus::cases(tests)? {
        let expected = case.join("expected.json");

        if expected.is_file() {
            covered.extend(expected_codes(&expected)?);
        }
    }

    Ok(covered)
}

/// The codes one `expected.json` names.
fn expected_codes(path: &Path) -> io::Result<Vec<String>> {
    let text = fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| io::Error::other(format!("{}: {error}", shown(path))))?;
    let Some(list) = value.get("diagnostics").and_then(Value::as_array) else {
        return Err(io::Error::other(format!(
            "{}: no `diagnostics` array",
            shown(path)
        )));
    };

    let mut codes = Vec::new();

    for diagnostic in list {
        let Some(code) = diagnostic.get("code").and_then(Value::as_str) else {
            return Err(io::Error::other(format!(
                "{}: a diagnostic has no `code` string",
                shown(path)
            )));
        };

        codes.push(code.to_owned());
    }

    Ok(codes)
}

/// A path as the corpus writes one, so a message does not depend on the platform.
fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A throwaway specification: a docs directory, a corpus, and the files in
    /// them.
    struct Spec {
        root: PathBuf,
    }

    impl Spec {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "warpboot-coverage-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("the temp root is writable");
            Self { root }
        }

        fn catalog(self, codes: &[(&str, &str)]) -> Self {
            let entries: Vec<Value> = codes
                .iter()
                .map(|(code, template)| {
                    serde_json::json!({
                        "code": code,
                        "severity": "error",
                        "template": template,
                        "params": [],
                        "fix": false,
                        "governed_by": [ { "document": "types.md", "sections": "§7" } ],
                    })
                })
                .collect();
            self.write(
                "docs/diagnostics.json",
                &serde_json::json!({ "codes": entries }).to_string(),
            );
            self
        }

        fn case(self, name: &str, codes: &[&str]) -> Self {
            let diagnostics: Vec<Value> = codes
                .iter()
                .map(|code| serde_json::json!({ "code": code, "severity": "error" }))
                .collect();
            self.write(
                &format!("tests/{name}/expected.json"),
                &serde_json::json!({ "contract": "3.1.0", "diagnostics": diagnostics }).to_string(),
            );
            self.write(&format!("tests/{name}/{name}.warp"), "module a\n");
            self
        }

        fn write(&self, relative: &str, contents: &str) {
            let path = self.root.join(relative);

            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("the directory is writable");
            }

            fs::write(path, contents).expect("the file is writable");
        }

        fn run(&self) -> Report {
            run(&self.root).expect("the specification is one the check can read")
        }
    }

    impl Drop for Spec {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_class_four_code_with_no_case_is_named() {
        let spec = Spec::new("missing")
            .catalog(&[("WARP-E0412", "unresolved-instruction-reference")])
            .case("0412-unresolved-instruction-reference", &[]);

        // A case with no diagnostics names no code at all.
        let report = spec.run();

        assert_eq!(
            report.missing,
            [Code {
                code: "WARP-E0412".to_owned(),
                template: "unresolved-instruction-reference".to_owned(),
            }]
        );
        assert!(!report.passes());
        assert_eq!(
            report.to_text(),
            "WARP-E0412 unresolved-instruction-reference: no case under tests/\n\
             0 of 1 codes in classes 1-4 have a case"
        );
    }

    #[test]
    fn a_case_that_names_several_codes_counts_for_each() {
        let spec = Spec::new("several")
            .catalog(&[
                ("WARP-E0101", "type-mismatch"),
                ("WARP-E0132", "effect-not-declared"),
                ("WARP-E0201", "use-after-move"),
                ("WARP-E0301", "recursive-type"),
            ])
            .case("0101-and-0132", &["WARP-E0101", "WARP-E0132"])
            .case("0201-use-after-move", &["WARP-E0201"])
            .case("0301-recursive-type", &["WARP-E0301"]);

        let report = spec.run();

        assert!(report.passes(), "{}", report.to_text());
        assert_eq!(report.covered(), 4);
        assert_eq!(report.catalogued.len(), 4);
    }

    #[test]
    fn a_name_counts_for_nothing_on_its_own() {
        // §7 lets a case be named for the code it pins, and the name is not the
        // evidence: the code a case covers is the code its expected file names.
        let spec = Spec::new("named")
            .catalog(&[("WARP-E0102", "unresolved-name")])
            .case("0102-unresolved-name", &["WARP-E0002"]);

        let report = spec.run();

        assert_eq!(report.missing.len(), 1);
        assert_eq!(report.missing[0].code, "WARP-E0102");
    }

    #[test]
    fn classes_outside_one_to_four_need_no_case() {
        let spec = Spec::new("classes")
            .catalog(&[
                ("WARP-E0001", "bad-escape"),
                ("WARP-E0508", "record-disagrees-with-tree"),
                ("WARP-W0001", "no-evidence-for-public-item"),
                ("WARP-E0020", "unclosed-delimiter"),
                ("WARP-E0412", "unresolved-instruction-reference"),
            ])
            .case("0412-unresolved-instruction-reference", &["WARP-E0412"]);

        let report = spec.run();

        assert_eq!(report.catalogued.len(), 1);
        assert!(report.passes(), "{}", report.to_text());
    }

    #[test]
    fn a_specification_that_does_not_carry_the_catalog_is_skipped() {
        let spec = Spec::new("skipped").case("0001-bad-escape", &["WARP-E0001"]);

        let report = spec.run();

        assert!(report.passes());
        assert!(report.catalogued.is_empty());

        let text = report.to_text();
        assert!(text.starts_with("skipped: "), "{text}");
        assert!(text.contains("docs/diagnostics.json"), "{text}");
    }

    #[test]
    fn a_catalog_that_is_not_the_catalog_is_an_error() {
        let spec = Spec::new("malformed");
        spec.write("docs/diagnostics.json", "{\"codes\": {}}");

        assert!(run(&spec.root).is_err());
    }

    #[test]
    fn a_code_whose_shape_the_contract_does_not_allow_is_an_error() {
        let spec = Spec::new("shape");
        spec.write(
            "docs/diagnostics.json",
            "{\"codes\": [{\"code\": \"E0101\", \"template\": \"type-mismatch\"}]}",
        );

        assert!(run(&spec.root).is_err());
    }

    #[test]
    fn a_tree_without_a_corpus_is_an_error() {
        let spec = Spec::new("no-corpus").catalog(&[("WARP-E0101", "type-mismatch")]);

        assert!(run(&spec.root).is_err());
    }

    #[test]
    fn a_class_is_the_first_digit_of_a_codes_number() {
        assert_eq!(class_of("WARP-E0001"), Some(0));
        assert_eq!(class_of("WARP-E0020"), Some(0));
        assert_eq!(class_of("WARP-E0101"), Some(1));
        assert_eq!(class_of("WARP-E0209"), Some(2));
        assert_eq!(class_of("WARP-E0304"), Some(3));
        assert_eq!(class_of("WARP-E0412"), Some(4));
        assert_eq!(class_of("WARP-E0508"), Some(5));
        assert_eq!(class_of("WARP-W0001"), Some(0));
        assert_eq!(class_of("warp-E0101"), None);
        assert_eq!(class_of("WARP-E101"), None);
        assert_eq!(class_of("WARP-X0101"), None);
        assert_eq!(class_of("WARP-E01011"), None);
        assert_eq!(class_of("WARP-E01a1"), None);
    }
}
