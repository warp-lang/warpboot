//! Running the corpus, as [corpus.md] §1–§5 defines it.
//!
//! A case is a directory of `.warp` files, and its expected result is the
//! `expected.json` beside them. A case is read the way the checker reads it —
//! the directory is a package, and its items get the IDs its text derives — so
//! an expected object may name an item and a span into its printed form
//! ([toolchain-api.md] §6). The comparison itself is §4's, in [`compare`]: both
//! sides are sorted by `(item, span.from, span.to, code)` and compared field by
//! field, and the first field that differs is named. A case with no
//! `expected.json` is an example and must produce nothing.
//!
//! [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md
//! [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::check::{self, Found};
use crate::files;

mod compare;

use compare::{compare, shown, sort};

/// One case's record on stdout, as §5 defines it.
#[derive(Debug)]
pub struct Outcome {
    /// The case's path from the corpus root's parent, `/`-separated.
    pub case: String,
    /// `ok` when the case produced no diagnostics, `errors` otherwise.
    pub status: &'static str,
    /// What the compiler produced, sorted as §4 sorts it.
    pub diagnostics: Vec<Value>,
}

impl Outcome {
    /// The JSON Lines object a client reads.
    pub fn to_json(&self) -> Value {
        json!({
            "case": self.case,
            "status": self.status,
            "diagnostics": self.diagnostics,
        })
    }
}

/// Where one case and its expected file disagree.
#[derive(Debug)]
pub struct Mismatch {
    /// The case, named the way stdout names it.
    pub case: String,
    /// The first differing field, or the reason there is no expected file.
    pub detail: String,
}

/// A whole corpus run.
#[derive(Debug, Default)]
pub struct Run {
    /// Every case, in sorted order by case path.
    pub outcomes: Vec<Outcome>,
    /// Every case that did not match, in the same order.
    pub mismatches: Vec<Mismatch>,
}

/// Runs every case under `root`.
pub fn run(root: &Path) -> io::Result<Run> {
    let mut run = Run::default();

    for case in cases(root)? {
        let name = case_name(root, &case);
        let diagnostics = diagnose_case(&case)?;

        let status = if diagnostics.is_empty() {
            "ok"
        } else {
            "errors"
        };

        if let Some(detail) = compare(&case, &diagnostics)? {
            run.mismatches.push(Mismatch {
                case: name.clone(),
                detail,
            });
        }

        run.outcomes.push(Outcome {
            case: name,
            status,
            diagnostics,
        });
    }

    Ok(run)
}

/// Every diagnostic a case produces, sorted as §4 sorts them.
///
/// The case is read by [`check::run`] as one package, item by item, so the
/// objects compared are the ones the checker answers with — an item-spanned
/// diagnostic included — rather than a second walk over the files that could
/// disagree with it.
///
/// This is the reading [`run`] compares against a case's `expected.json`, made
/// public so a property over the corpus reads a case exactly as the corpus does
/// instead of keeping a second copy of the loop ([`fixcheck`]).
///
/// [`fixcheck`]: crate::fixcheck
pub fn diagnose_case(case: &Path) -> io::Result<Vec<Value>> {
    let answer = check::run(&check::Request {
        roots: vec![case.to_path_buf()],
        only: Vec::new(),
    });

    if let Some(incomplete) = answer
        .incomplete
        .iter()
        .find(|incomplete| incomplete.path.is_some())
    {
        return Err(io::Error::other(format!(
            "{}: {}",
            shown(case),
            incomplete.because
        )));
    }

    let mut diagnostics: Vec<Value> = answer.diagnostics.iter().map(Found::to_json).collect();
    sort(&mut diagnostics);
    Ok(diagnostics)
}

/// Every case under `root`, sorted by path: each immediate subdirectory whose
/// subtree holds a `.warp` file.
///
/// A case owns its whole subtree, so `lexer/scan.warp` inside a case is that
/// case's second file and declares `module lexer::scan` (§1). Cases do not nest:
/// a directory that groups cases is itself a case under this rule, which is why
/// the corpus is flat — `examples/<case>` and `tests/<case>`.
pub fn cases(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut cases = Vec::new();

    for entry in entries(root)? {
        if entry.is_dir() && !files::collect(&entry)?.is_empty() {
            cases.push(entry);
        }
    }

    Ok(cases)
}

fn entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    Ok(entries)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A case named from its corpus root's parent, as §5's records are:
/// `tests/0001-effect-not-declared`.
///
/// Public so a property over the corpus names a case the way the corpus does
/// ([`fixcheck`]).
///
/// [`fixcheck`]: crate::fixcheck
pub fn case_name(root: &Path, case: &Path) -> String {
    match file_name(root) {
        name if name.is_empty() => relative(root, case),
        name => format!("{name}/{}", relative(root, case)),
    }
}

/// A file's path inside its case, `/`-separated: names must not depend on where
/// the corpus is checked out for two implementations to agree on them.
fn relative(case: &Path, file: &Path) -> String {
    file.strip_prefix(case)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway corpus tree under the system temp directory.
    struct Tree {
        root: PathBuf,
    }

    impl Tree {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("warpboot-corpus-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("the temp root is writable");
            Self { root }
        }

        fn write(&self, relative: &str, contents: &[u8]) {
            let path = self.root.join(relative);
            fs::create_dir_all(path.parent().expect("a file has a directory"))
                .expect("the case directory is writable");
            fs::write(path, contents).expect("the file is writable");
        }

        fn run(&self) -> Run {
            run(&self.root).expect("the corpus runs")
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// A case path without the temp root's own name in front of it.
    fn without_root(run: &Run, index: usize) -> &str {
        run.outcomes[index]
            .case
            .split_once('/')
            .map(|(_, rest)| rest)
            .expect("a case is named from the root's parent")
    }

    fn expected(with: &str) -> String {
        format!(
            "{{\"contract\": \"{}\", \"diagnostics\": [{with}]}}",
            crate::contract::CONTRACT
        )
    }

    /// `A_CASE`'s one diagnostic: the `;` at byte 43.
    const SEMICOLON: &str = "{\"code\":\"WARP-E0002\",\"severity\":\"error\",\
        \"span\":{\"file\":\"a.warp\",\"from\":43,\"to\":44},\
        \"message\":{\"template\":\"unexpected-semicolon\",\"params\":{}},\
        \"docs\":\"https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0002.md\",\
        \"related\":[]}";

    const A_CASE: &str = "module a\n\nfn main() -> Unit {\n    let x = 1;\n}\n";

    /// Two items, so a case can be shown to be more than one file.
    const TWO: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";

    #[test]
    fn a_case_is_read_as_a_package_with_the_ids_its_text_derives() {
        let tree = Tree::new("package");
        tree.write("pkg/a.warp", TWO.as_bytes());

        let case = tree.root.join("pkg");
        let package = crate::package::Package::read(&case).expect("the case reads as a package");

        let ids: Vec<&str> = package.modules()[0]
            .items
            .iter()
            .map(|assigned| assigned.id.as_str())
            .collect();
        assert_eq!(ids.len(), 2, "the case holds two items, not one file");
        assert_eq!(
            ids[0],
            crate::identity::id(crate::identity::Kind::Function, "a", "one", 0),
            "an expected file names the ID the case's text derives (corpus.md §3)"
        );
    }

    #[test]
    fn a_case_is_read_the_way_the_checker_answers() {
        let tree = Tree::new("as-check");
        tree.write("pkg/a.warp", A_CASE.as_bytes());

        let case = tree.root.join("pkg");
        let from_corpus = diagnose_case(&case).expect("the case reads");
        let answer = check::run(&check::Request {
            roots: vec![case],
            only: Vec::new(),
        });
        let mut from_check: Vec<Value> = answer.diagnostics.iter().map(Found::to_json).collect();
        sort(&mut from_check);

        assert_eq!(from_corpus, from_check);
        assert_eq!(from_corpus.len(), 1);
        assert_eq!(from_corpus[0]["code"], "WARP-E0002");
    }

    #[test]
    fn a_case_is_read_as_a_package_so_its_records_are_read_too() {
        let tree = Tree::new("records");
        tree.write("pkg/warp.toml", b"name = \"pkg\"\n");
        tree.write("pkg/a.warp", b"module a\n\nfn one() -> Int {\n    1\n}\n");

        let gone = crate::identity::id(crate::identity::Kind::Function, "a", "gone", 0);
        let record = crate::records::Record {
            kind: crate::identity::Kind::Function,
            birth_module: "a".to_owned(),
            birth_name: "gone".to_owned(),
            ordinal: 0,
            module: "a".to_owned(),
            name: "gone".to_owned(),
            retired: false,
        };
        crate::records::Registry::write(&tree.root.join("pkg"), &gone, &record)
            .expect("the record is written");

        let diagnostics = diagnose_case(&tree.root.join("pkg")).expect("the case reads");

        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0]["code"], "WARP-E0508");
    }

    #[test]
    fn a_case_with_no_diagnostics_is_ok() {
        let tree = Tree::new("ok");
        tree.write(
            "clean/a.warp",
            b"module a\n\nfn main() -> Unit {\n    let x = 1\n}\n",
        );

        let run = tree.run();

        assert_eq!(run.outcomes.len(), 1);
        assert_eq!(without_root(&run, 0), "clean");
        assert_eq!(run.outcomes[0].status, "ok");
        assert!(run.mismatches.is_empty(), "{:?}", run.mismatches);
    }

    #[test]
    fn an_expected_file_that_matches_is_ok() {
        let tree = Tree::new("matches");
        tree.write("a-sem/a.warp", A_CASE.as_bytes());
        tree.write("a-sem/expected.json", expected(SEMICOLON).as_bytes());

        let run = tree.run();

        assert_eq!(run.outcomes[0].status, "errors");
        assert!(run.mismatches.is_empty(), "{:?}", run.mismatches);
        assert_eq!(
            run.outcomes[0].to_json()["diagnostics"][0]["code"],
            "WARP-E0002"
        );
    }

    #[test]
    fn a_wrong_expected_file_names_the_case_and_the_field() {
        let tree = Tree::new("wrong");
        tree.write("a-sem/a.warp", A_CASE.as_bytes());
        let wrong = SEMICOLON.replace("\"from\":43", "\"from\":42");
        tree.write("a-sem/expected.json", expected(&wrong).as_bytes());

        let run = tree.run();

        assert_eq!(run.mismatches.len(), 1);
        assert!(run.mismatches[0].case.ends_with("a-sem"));
        assert_eq!(
            run.mismatches[0].detail,
            "diagnostics[0].span.from: expected 42, got 43"
        );
    }

    #[test]
    fn a_missing_diagnostic_is_named_by_its_position() {
        let tree = Tree::new("short");
        tree.write("a-sem/a.warp", A_CASE.as_bytes());
        tree.write("a-sem/expected.json", expected("").as_bytes());

        let run = tree.run();

        assert_eq!(
            run.mismatches[0].detail,
            "diagnostics: expected 0 entries, got 1"
        );
    }

    #[test]
    fn an_example_that_reports_anything_fails() {
        let tree = Tree::new("example");
        tree.write("a-sem/a.warp", A_CASE.as_bytes());

        let run = tree.run();

        assert_eq!(without_root(&run, 0), "a-sem");
        assert_eq!(
            run.mismatches[0].detail,
            "diagnostics: expected 0 entries, got 1"
        );
    }

    #[test]
    fn a_case_file_whose_declaration_disagrees_with_its_path_is_reported() {
        let tree = Tree::new("mismatch");
        tree.write("bad/warp.toml", b"name = \"bad\"\n");
        tree.write("bad/check/scan.warp", b"module lexer::scan\n");

        let run = tree.run();

        let diagnostic = &run.outcomes[0].to_json()["diagnostics"][0];
        assert_eq!(diagnostic["code"], "WARP-E0303");
        assert_eq!(diagnostic["span"]["file"], "check/scan.warp");
        assert_eq!(
            diagnostic["message"]["params"],
            json!({ "declared": "lexer::scan", "derived": "check::scan" })
        );
        assert!(diagnostic.get("item").is_none(), "{diagnostic}");
        assert!(diagnostic.get("fix").is_none(), "{diagnostic}");
    }

    #[test]
    fn cases_are_sorted_and_a_directory_without_source_is_not_a_case() {
        let tree = Tree::new("order");
        tree.write("b/a.warp", b"module a\n");
        tree.write("a/a.warp", b"module a\n");
        tree.write("not-a-case/readme.txt", b"no source here\n");

        let run = tree.run();

        let names: Vec<&str> = (0..run.outcomes.len())
            .map(|index| without_root(&run, index))
            .collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn a_file_is_named_by_its_path_inside_the_case() {
        let tree = Tree::new("nested");
        tree.write(
            "deep/warp.toml",
            b"name = \"deep\"
",
        );
        tree.write("deep/inner/a.warp", A_CASE.as_bytes());
        tree.write("deep/outer.warp", b"module outer\n");

        let run = tree.run();

        assert_eq!(without_root(&run, 0), "deep");
        let file = run.outcomes[0].diagnostics[0]["span"]["file"]
            .as_str()
            .expect("a file span");
        assert_eq!(file, "inner/a.warp");
    }

    #[test]
    fn an_expected_file_without_diagnostics_is_refused() {
        let tree = Tree::new("no-diagnostics");
        tree.write("a-sem/a.warp", A_CASE.as_bytes());
        tree.write("a-sem/expected.json", b"{\"more\": []}");

        let error = run(&tree.root).expect_err("a case must list its diagnostics");

        assert!(error.to_string().contains("no `diagnostics` array"));
    }
}
