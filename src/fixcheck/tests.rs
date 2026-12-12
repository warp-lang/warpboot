//! The property's tests: the judgement on its own, and the machinery end to
//! end on synthetic cases, so the check job proves a broken fix fails even
//! while the corpus offers none.

use super::*;

/// A throwaway corpus root, and a case under it.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "warpboot-fixcheck-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a")).expect("the temp root is writable");
        Self { root }
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("a file has a directory"))
            .expect("the case directory is writable");
        fs::write(path, contents).expect("the file is writable");
    }

    /// One case: a module the checker accepts, and a file whose declaration
    /// disagrees with its path, which is `WARP-E0303` and no item.
    fn with_a_case(name: &str) -> Self {
        let tree = Self::new(name);
        tree.write("a/a.warp", "module a\n\nfn one() -> Int {\n    1\n}\n");
        tree.write("a/mismatch.warp", "module elsewhere\n");
        tree
    }

    fn case(&self) -> PathBuf {
        self.root.join("a")
    }

    fn run(&self) -> Report {
        run(&self.root).expect("the property runs")
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// The ID of the first item of the case's module `a`.
fn item_id(case: &Path) -> String {
    let package = Package::read(case).expect("the case reads as a package");
    package
        .modules()
        .iter()
        .flat_map(|module| module.items.iter())
        .map(|assigned| assigned.id.clone())
        .next()
        .expect("the case holds an item")
}

fn expected(diagnostics: &str) -> String {
    format!(
        "{{\"contract\": \"{}\", \"diagnostics\": [{diagnostics}]}}",
        crate::contract::CONTRACT
    )
}

fn offer(title: &str, edits: &str) -> String {
    format!("{{\"title\": \"{title}\", \"edits\": {edits}}}")
}

#[test]
fn a_corpus_that_offers_no_fix_is_skipped_with_a_reason() {
    let tree = Tree::with_a_case("none");
    tree.write("a/expected.json", expected("{\"code\": \"WARP-E0303\"}"));

    let report = tree.run();

    assert_eq!(report.cases, 1);
    assert_eq!(report.fixes(), 0);
    assert!(report.failures.is_empty());
    let reason = report.skipped().expect("a corpus with no fix says so");
    assert!(reason.contains("nothing to run on"), "{reason}");
    assert!(reason.contains("1 case(s)"), "{reason}");
}

#[test]
fn a_fix_the_patch_refuses_is_named_by_case_and_code() {
    let tree = Tree::with_a_case("refused");
    let edits = json!([{ "item": "w1:nonexistentitemid000000000", "rename": "two" }]);
    let fix = offer("Rename it", &edits.to_string());
    tree.write(
        "a/expected.json",
        expected(&format!("{{\"code\": \"WARP-E0303\", \"fix\": [{fix}]}}")),
    );

    let report = tree.run();

    assert_eq!(report.fixes(), 1);
    assert_eq!(report.failures.len(), 1, "{}", report.lines());
    let failure = &report.failures[0];
    assert!(failure.fix.case.ends_with("a"), "{}", failure.fix.case);
    assert_eq!(failure.fix.code, "WARP-E0303");
    assert!(
        failure.because.contains("WARP-E0501"),
        "{}",
        failure.because
    );
}

#[test]
fn a_fix_that_applies_but_does_not_stop_its_code_fails() {
    let tree = Tree::with_a_case("still-fires");
    let id = item_id(&tree.case());
    let edits = json!([{ "item": id, "rename": "two" }]);
    let fix = offer("Rename it", &edits.to_string());
    tree.write(
        "a/expected.json",
        expected(&format!("{{\"code\": \"WARP-E0303\", \"fix\": [{fix}]}}")),
    );

    let report = tree.run();

    assert_eq!(report.fixes(), 1);
    assert_eq!(report.proved(), 0);
    assert_eq!(report.failures.len(), 1, "{}", report.lines());
    assert!(
        report.failures[0].because.contains("still fires"),
        "{}",
        report.failures[0].because
    );
}

#[test]
fn a_fix_that_is_not_a_list_is_a_failure() {
    let tree = Tree::with_a_case("not-a-list");
    tree.write(
        "a/expected.json",
        expected("{\"code\": \"WARP-E0303\", \"fix\": \"none\"}"),
    );

    let report = tree.run();

    assert_eq!(report.fixes(), 0);
    assert_eq!(report.failures.len(), 1, "{}", report.lines());
    assert!(
        report.failures[0].because.contains("not a list"),
        "{}",
        report.failures[0].because
    );
}

#[test]
fn a_fix_with_no_edits_is_a_failure() {
    let tree = Tree::with_a_case("no-edits");
    let fix = offer("Declare it", "[]");
    tree.write(
        "a/expected.json",
        expected(&format!("{{\"code\": \"WARP-E0303\", \"fix\": [{fix}]}}")),
    );

    let report = tree.run();

    assert_eq!(report.fixes(), 1);
    assert_eq!(report.failures.len(), 1, "{}", report.lines());
    assert!(
        report.failures[0].because.contains("no edits"),
        "{}",
        report.failures[0].because
    );
}

#[test]
fn an_honest_fix_is_proved() {
    let before = ["WARP-E0303".to_owned(), "WARP-W0001".to_owned()];
    let after = ["WARP-W0001".to_owned()];

    assert_eq!(judge("WARP-E0303", &before, &after), Ok(()));
}

#[test]
fn a_fix_on_a_code_that_does_not_fire_is_not_exercised() {
    let before = Vec::new();
    let after = Vec::new();

    let failure = judge("WARP-E0303", &before, &after).expect_err("nothing fired");
    assert!(failure.contains("not exercised"), "{failure}");
}

#[test]
fn a_fix_that_leaves_its_code_firing_fails() {
    let before = ["WARP-E0303".to_owned()];
    let after = ["WARP-E0303".to_owned()];

    let failure = judge("WARP-E0303", &before, &after).expect_err("it still fires");
    assert!(failure.contains("still fires"), "{failure}");
}

#[test]
fn a_fix_that_makes_another_code_fire_fails() {
    let before = ["WARP-E0303".to_owned()];
    let after = ["WARP-E0011".to_owned()];

    let failure = judge("WARP-E0303", &before, &after).expect_err("a code appeared");
    assert!(failure.contains("WARP-E0011"), "{failure}");
    assert!(failure.contains("did not report"), "{failure}");
}
