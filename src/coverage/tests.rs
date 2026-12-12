//! The check's own tests.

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
        run_against(&self.root, r#"{"codes":[]}"#)
            .expect("the specification is one the check can read")
    }

    fn run_with(&self, baseline: &str) -> Report {
        run_against(&self.root, baseline).expect("the specification is one the check can read")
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
    assert_eq!(report.gaps, report.missing);
    assert!(!report.passes());
    assert_eq!(
        report.to_text(),
        "WARP-E0412 unresolved-instruction-reference: no case under tests/ and not in the baseline\n\
         0 of 1 codes in classes 1-4 have a case; new gaps: 1, stale entries: 0"
    );
}

#[test]
fn a_code_with_no_case_that_the_baseline_names_passes() {
    let spec = Spec::new("baselined")
        .catalog(&[("WARP-E0303", "module-path-mismatch")])
        .case("0303-module-path-mismatch", &[]);

    let report =
        spec.run_with(r#"{"codes":[{"code":"WARP-E0303","reason":"the case has not landed"}]}"#);

    assert!(report.passes(), "{}", report.to_text());
    assert_eq!(report.missing.len(), 1);
    assert!(report.gaps.is_empty());
    assert!(report.stale.is_empty());
    assert_eq!(
        report.to_text(),
        "0 of 1 codes in classes 1-4 have a case; every code with no case is in the baseline"
    );
}

#[test]
fn an_uncased_code_the_baseline_does_not_name_is_a_new_gap() {
    let spec = Spec::new("new-gap")
        .catalog(&[
            ("WARP-E0101", "type-mismatch"),
            ("WARP-E0102", "unresolved-name"),
            ("WARP-E0103", "argument-count-mismatch"),
        ])
        .case("0101-type-mismatch", &["WARP-E0101"]);

    let report =
        spec.run_with(r#"{"codes":[{"code":"WARP-E0103","reason":"the case has not landed"}]}"#);

    assert!(!report.passes());
    assert_eq!(report.gaps.len(), 1);
    assert_eq!(report.gaps[0].code, "WARP-E0102");
    assert!(report.stale.is_empty(), "{}", report.to_text());
    assert!(
        report
            .to_text()
            .contains("WARP-E0102 unresolved-name: no case under tests/ and not in the baseline"),
        "{}",
        report.to_text()
    );
}

#[test]
fn a_baseline_entry_whose_code_now_has_a_case_is_stale() {
    let spec = Spec::new("stale")
        .catalog(&[("WARP-E0303", "module-path-mismatch")])
        .case("0303-module-path-mismatch", &["WARP-E0303"]);

    let report =
        spec.run_with(r#"{"codes":[{"code":"WARP-E0303","reason":"the case has not landed"}]}"#);

    assert!(!report.passes());
    assert!(report.gaps.is_empty());
    assert_eq!(
        report.stale,
        [Stale {
            code: "WARP-E0303".to_owned(),
            template: Some("module-path-mismatch".to_owned()),
        }]
    );
    assert_eq!(
        report.to_text(),
        "WARP-E0303 module-path-mismatch: in the baseline but now has a case; remove its entry\n\
         1 of 1 codes in classes 1-4 have a case; new gaps: 0, stale entries: 1"
    );
}

#[test]
fn a_baseline_entry_the_catalog_no_longer_carries_is_stale() {
    let spec = Spec::new("retired")
        .catalog(&[("WARP-E0303", "module-path-mismatch")])
        .case("0303-module-path-mismatch", &["WARP-E0303"]);

    let report =
        spec.run_with(r#"{"codes":[{"code":"WARP-E0309","reason":"the case has not landed"}]}"#);

    assert!(!report.passes());
    assert_eq!(
        report.stale,
        [Stale {
            code: "WARP-E0309".to_owned(),
            template: None,
        }]
    );
    assert!(
        report
            .to_text()
            .contains("WARP-E0309: in the baseline but not in the catalog; remove its entry"),
        "{}",
        report.to_text()
    );
}

#[test]
fn an_empty_baseline_with_every_code_cased_passes() {
    // Milestone 6's end state: the baseline is empty and criterion 1 holds.
    let spec = Spec::new("empty")
        .catalog(&[("WARP-E0303", "module-path-mismatch")])
        .case("0303-module-path-mismatch", &["WARP-E0303"]);

    let report = spec.run();

    assert!(report.passes(), "{}", report.to_text());
    assert!(report.missing.is_empty());
    assert_eq!(report.to_text(), "1 of 1 codes in classes 1-4 have a case");
}

#[test]
fn a_baseline_that_is_not_the_baseline_is_an_error() {
    let spec = Spec::new("bad-baseline")
        .catalog(&[("WARP-E0303", "module-path-mismatch")])
        .case("0303-module-path-mismatch", &[]);

    for text in [
        "not json",
        r#"{"codes":{}}"#,
        r#"{"codes":[{"reason":"no code"}]}"#,
        r#"{"codes":[{"code":"WARP-E0303"}]}"#,
        r#"{"codes":[{"code":"WARP-E0303","reason":"  "}]}"#,
        r#"{"codes":[{"code":"WARP-E0303","reason":"one"},{"code":"WARP-E0303","reason":"two"}]}"#,
        r#"{"codes":[{"code":"E0303","reason":"the prefix is missing"}]}"#,
        r#"{"codes":[{"code":"WARP-E0508","reason":"not a code of the four classes"}]}"#,
    ] {
        assert!(
            run_against(&spec.root, text).is_err(),
            "this should be refused: {text}"
        );
    }
}

#[test]
fn the_committed_baseline_is_the_baseline() {
    let baseline = baseline(BASELINE).expect("coverage-baseline.json is the baseline");

    assert!(
        !baseline.is_empty(),
        "an empty committed baseline means every code of the four classes has a case"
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
