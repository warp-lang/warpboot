//! The command line, exercised the way a client exercises it: as a process.

use std::io::Write as _;
use std::process::{Command, Output, Stdio};

fn warpboot(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_warpboot"))
        .args(args)
        .output()
        .expect("warpboot should run")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// One file whose only item is a function, and one whose items are two.
const ONE: &str = "module a\n\nfn one() -> Int {\n    1\n}\n";
const TWO: &str = "module a\n\nfn one() -> Int {\n    1\n}\n\nfn two() -> Int {\n    2\n}\n";

/// Runs a whole `serve` session: writes `input`, closes the pipe, reads the answer.
fn serve(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_warpboot"))
        .arg("serve")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("serve should start");

    {
        let mut stdin = child.stdin.take().expect("stdin is piped");
        stdin
            .write_all(input.as_bytes())
            .expect("the session reads");
    }

    child.wait_with_output().expect("serve should finish")
}

#[test]
fn version_prints_the_versions_the_compiler_speaks() {
    let output = warpboot(&["version"]);

    assert!(output.status.success(), "version should exit 0");
    let text = stdout(&output);
    assert!(text.contains("language 0.1.0"), "{text}");
    assert!(
        text.contains(&format!("contract {}", warpboot::contract::CONTRACT)),
        "{text}"
    );
    assert!(
        text.contains(&format!("spec {}", &warpboot::spec::pinned_commit()[..7])),
        "{text}"
    );
}

#[test]
fn a_bare_invocation_prints_help_and_succeeds() {
    let output = warpboot(&[]);

    assert!(output.status.success());
    assert!(stdout(&output).contains("usage: warpboot"));
}

#[test]
fn an_unknown_command_exits_2_and_says_why() {
    let output = warpboot(&["frobnicate"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("unknown command `frobnicate`"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn serve_answers_the_handshake_over_a_pipe() {
    let output = serve(
        &[],
        concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#,
            "\n"
        ),
    );

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().map(str::trim).collect::<Vec<_>>();
    assert_eq!(lines.len(), 2, "{lines:?}");

    let hello: serde_json::Value = serde_json::from_str(lines[0]).expect("a JSON object");
    assert_eq!(hello["result"]["contract"], warpboot::contract::CONTRACT);
    assert_eq!(hello["result"]["language"], "0.1.0");
}

#[test]
fn a_contract_it_does_not_speak_exits_2_without_answering() {
    let next = format!(
        "{}.0.0",
        warpboot::contract::major(warpboot::contract::CONTRACT).expect("a version") + 1
    );
    let output = serve(&["--contract", &next], "");

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains(&next), "{}", stderr(&output));
}

#[test]
fn serve_refuses_a_major_from_the_client_with_an_error_object() {
    let next = format!(
        "{}.1.0",
        warpboot::contract::major(warpboot::contract::CONTRACT).expect("a version") + 1
    );
    let output = serve(
        &[],
        &format!(
            r#"{{"jsonrpc":"2.0","id":9,"method":"initialize","params":{{"contract":"{next}"}}}}"#
        ),
    );

    assert_eq!(output.status.code(), Some(2));
    let answer: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("a JSON object");
    assert_eq!(answer["error"]["code"], -32001);
}

/// A directory of a test's own, removed when the test is done with it.
struct Tree(std::path::PathBuf);

impl Tree {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("warpboot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary tree");
        Tree(path)
    }

    fn write(&self, name: &str, contents: &str) {
        let path = self.0.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("a parent directory");
        }
        std::fs::write(&path, contents).expect("a source file");
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().expect("a UTF-8 path").to_owned()
    }

    fn root(&self) -> String {
        self.0.to_str().expect("a UTF-8 path").to_owned()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_clean_file_checks_ok() {
    let tree = Tree::new("clean");
    tree.write("a.warp", ONE);

    let output = warpboot(&["check", "--json", &tree.path("a.warp")]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "ok");
    assert_eq!(report["checked"], 1, "one item, not one file");
    assert_eq!(report["diagnostics"], serde_json::json!([]));
}

#[test]
fn a_missing_final_newline_is_a_diagnostic_and_exit_1() {
    let tree = Tree::new("newline");
    tree.write("a.warp", "module a");

    let output = warpboot(&["check", "--json", &tree.path("a.warp")]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "errors");
    assert_eq!(report["diagnostics"][0]["code"], "WARP-E0011");
    assert_eq!(report["diagnostics"][0]["span"]["file"], "a.warp");
    assert!(report["diagnostics"][0].get("item").is_none());
    assert!(report["diagnostics"][0].get("fix").is_none());
}

#[test]
fn a_tree_is_checked_item_by_item() {
    let tree = Tree::new("tree");
    tree.write("warp.toml", "name = \"tree\"\n");
    tree.write("a.warp", TWO);
    tree.write("nested/bad.warp", "module nested.bad");

    let output = warpboot(&["check", "--json", &tree.root()]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(
        report["checked"], 2,
        "the two items of `a.warp`, not the two files"
    );
    assert_eq!(report["diagnostics"].as_array().expect("an array").len(), 1);
    assert_eq!(report["diagnostics"][0]["span"]["file"], "nested/bad.warp");
}

#[test]
fn a_directory_of_packages_checks_each_file_as_its_own() {
    let tree = Tree::new("examples");
    tree.write(
        "examples/arithmetic/arithmetic.warp",
        "module arithmetic\n\nfn one() -> Int {\n    1\n}\n",
    );
    tree.write(
        "examples/hello/hello.warp",
        "module hello\n\nfn greeting() -> Int {\n    0\n}\n",
    );

    let output = warpboot(&["check", "--json", &tree.path("examples")]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "ok");
    assert_eq!(report["checked"], 2, "one item from each example");
    assert_eq!(report["diagnostics"], serde_json::json!([]));

    let one = warpboot(&["check", "--json", &tree.path("examples/arithmetic")]);

    assert_eq!(one.status.code(), Some(0), "{}", stderr(&one));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&one).trim()).expect("one response object");
    assert_eq!(report["status"], "ok");
    assert_eq!(report["checked"], 1);
}

#[test]
fn a_file_under_a_nested_directory_derives_its_stem() {
    let tree = Tree::new("nested-stem");
    tree.write(
        "examples/deep/arithmetic.warp",
        "module arithmetic\n\nfn one() -> Int {\n    1\n}\n",
    );

    let output = warpboot(&["check", "--json", &tree.path("examples")]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "ok");
    assert_eq!(report["checked"], 1);
    assert_eq!(report["diagnostics"], serde_json::json!([]));
}

#[test]
fn a_module_that_disagrees_with_its_file_is_reported_and_exits_1() {
    let tree = Tree::new("module-mismatch");
    tree.write("warp.toml", "name = \"mismatch\"\n");
    tree.write(
        "check/scan.warp",
        "module lexer::scan\n\nfn one() -> Int {\n    1\n}\n",
    );

    let output = warpboot(&["check", "--json", &tree.root()]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "errors");
    assert_eq!(report["checked"], 1);
    assert_eq!(
        report["diagnostics"],
        serde_json::json!([{
            "code": "WARP-E0303",
            "severity": "error",
            "span": { "file": "check/scan.warp", "from": 0, "to": 18 },
            "message": {
                "template": "module-path-mismatch",
                "params": { "declared": "lexer::scan", "derived": "check::scan" }
            },
            "docs": "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0303.md",
            "related": []
        }]),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_two_item_package_reports_two_checked() {
    let tree = Tree::new("package");
    tree.write("warp.toml", "name = \"package\"\n");
    tree.write("a.warp", TWO);

    let output = warpboot(&["check", "--json", &tree.root()]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "ok");
    assert_eq!(report["checked"], 2);
    assert_eq!(report["cached"], 0, "there is no cache yet: #94");
}

#[test]
fn only_selects_the_item_it_names() {
    let tree = Tree::new("only");
    tree.write("warp.toml", "name = \"only\"\n");
    tree.write("a.warp", TWO);

    let root = std::path::PathBuf::from(tree.root());
    let package = warpboot::package::Package::read(&root).expect("the package reads");
    let id = package.modules()[0].items[1].id.clone();

    let output = warpboot(&["check", "--json", "--only", &id, &tree.root()]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["checked"], 1);
    assert_eq!(report["incomplete"], serde_json::json!([]));
}

#[test]
fn only_naming_no_item_is_incomplete_and_exit_3() {
    let tree = Tree::new("only-missing");
    tree.write("a.warp", TWO);

    let output = warpboot(&[
        "check",
        "--json",
        "--only",
        "w1:00000000000000000000000000",
        &tree.root(),
    ]);

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "incomplete");
    assert_eq!(
        report["incomplete"][0]["item"],
        "w1:00000000000000000000000000"
    );
}

#[test]
fn a_record_that_disagrees_is_incomplete_and_names_the_item() {
    let tree = Tree::new("disagreement");
    tree.write("warp.toml", "name = \"disagreement\"\n");
    tree.write("a.warp", ONE);

    let gone = warpboot::identity::id(warpboot::identity::Kind::Function, "a", "gone", 0);
    let record = warpboot::records::Record {
        kind: warpboot::identity::Kind::Function,
        birth_module: "a".to_owned(),
        birth_name: "gone".to_owned(),
        ordinal: 0,
        module: "a".to_owned(),
        name: "gone".to_owned(),
        retired: false,
    };
    warpboot::records::Registry::write(std::path::Path::new(&tree.root()), &gone, &record)
        .expect("the record is writable");

    let output = warpboot(&["check", "--json", &tree.root()]);

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "incomplete");
    assert_eq!(report["checked"], 0, "a disagreeing package holds no items");
    assert_eq!(report["incomplete"][0]["item"], gone);
    assert_eq!(
        report["incomplete"][0]["because"],
        "no item at this record's kind, module, and name"
    );
    assert_eq!(report["diagnostics"][0]["code"], "WARP-E0508");
}

#[test]
fn a_path_that_does_not_exist_is_incomplete_and_exit_3() {
    let output = warpboot(&["check", "--json", "no-such-directory-anywhere"]);

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("one response object");
    assert_eq!(report["status"], "incomplete");
}

#[test]
fn a_corpus_runs_every_case_and_exits_0() {
    let tree = Tree::new("corpus-ok");
    tree.write("cases/clean/a.warp", "module a\n");
    tree.write("cases/broken/a.warp", "module a\n\nlet x = 1;\n");
    tree.write(
        "cases/broken/expected.json",
        &format!(
            "{{\"contract\": \"{}\", \"diagnostics\": [{}]}}",
            warpboot::contract::CONTRACT,
            semicolon("a.warp", 19)
        ),
    );

    let output = warpboot(&["corpus", &tree.path("cases")]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let lines: Vec<serde_json::Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("one object per case"))
        .collect();
    assert_eq!(lines.len(), 2, "{}", stdout(&output));
    assert_eq!(lines[0]["case"], "cases/broken");
    assert_eq!(lines[0]["status"], "errors");
    assert_eq!(lines[1]["case"], "cases/clean");
    assert_eq!(lines[1]["status"], "ok");
}

#[test]
fn a_corpus_that_disagrees_names_the_case_and_the_field_and_exits_1() {
    let tree = Tree::new("corpus-wrong");
    tree.write("cases/broken/a.warp", "module a\n\nlet x = 1;\n");
    tree.write(
        "cases/broken/expected.json",
        &format!(
            "{{\"contract\": \"{}\", \"diagnostics\": [{}]}}",
            warpboot::contract::CONTRACT,
            semicolon("a.warp", 18)
        ),
    );

    let output = warpboot(&["corpus", &tree.path("cases")]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(text.contains("cases/broken"), "{text}");
    assert!(
        text.contains("diagnostics[0].span.from: expected 18, got 19"),
        "{text}"
    );
}

#[test]
fn a_corpus_needs_a_directory() {
    let output = warpboot(&["corpus"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains("needs a directory of cases"));
}

/// The `WARP-E0002` object a case's expected file lists, at `from`.
fn semicolon(file: &str, from: usize) -> String {
    format!(
        "{{\"code\":\"WARP-E0002\",\"severity\":\"error\",\
         \"span\":{{\"file\":\"{file}\",\"from\":{from},\"to\":{}}},\
         \"message\":{{\"template\":\"unexpected-semicolon\",\"params\":{{}}}},\
         \"docs\":\"https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0002.md\",\
         \"related\":[]}}",
        from + 1
    )
}

#[test]
fn a_specification_without_the_catalog_is_skipped_and_succeeds() {
    let spec = Tree::new("coverage-skipped");

    let output = warpboot(&["coverage", &spec.root()]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("skipped: "), "{text}");
    assert!(text.contains("docs/diagnostics.json"), "{text}");
}

#[test]
fn a_code_of_the_four_classes_with_no_case_exits_1_and_is_named() {
    let spec = Tree::new("coverage-gap");
    spec.write(
        "docs/diagnostics.json",
        &catalog(&[("WARP-E0132", "effect-not-declared")]),
    );
    spec.write("tests/0132-effect-not-declared/a.warp", "module a\n");
    spec.write(
        "tests/0132-effect-not-declared/expected.json",
        "{\"contract\":\"3.2.0\",\"diagnostics\":[]}",
    );
    spec.write("baseline.json", "{\"codes\":[]}");

    let output = warpboot(&[
        "coverage",
        "--baseline",
        &spec.path("baseline.json"),
        &spec.root(),
    ]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains(
            "WARP-E0132 effect-not-declared: no case under tests/ and not in the baseline"
        ),
        "{text}"
    );
    assert!(text.contains("0 of 1 codes in classes 1-4"), "{text}");
}

#[test]
fn a_code_the_baseline_names_exits_0() {
    let spec = Tree::new("coverage-baselined");
    spec.write(
        "docs/diagnostics.json",
        &catalog(&[("WARP-E0132", "effect-not-declared")]),
    );
    spec.write("tests/0132-effect-not-declared/a.warp", "module a\n");
    spec.write(
        "tests/0132-effect-not-declared/expected.json",
        "{\"contract\":\"3.2.0\",\"diagnostics\":[]}",
    );
    spec.write(
        "baseline.json",
        "{\"codes\":[{\"code\":\"WARP-E0132\",\"reason\":\"not implemented yet\"}]}",
    );

    let output = warpboot(&[
        "coverage",
        "--baseline",
        &spec.path("baseline.json"),
        &spec.root(),
    ]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("every code with no case is in the baseline"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_baseline_entry_that_now_has_a_case_exits_1() {
    let spec = Tree::new("coverage-stale");
    spec.write(
        "docs/diagnostics.json",
        &catalog(&[("WARP-E0132", "effect-not-declared")]),
    );
    spec.write("tests/0132-effect-not-declared/a.warp", "module a\n");
    spec.write(
        "tests/0132-effect-not-declared/expected.json",
        "{\"contract\":\"3.2.0\",\"diagnostics\":[{\"code\":\"WARP-E0132\"}]}",
    );
    spec.write(
        "baseline.json",
        "{\"codes\":[{\"code\":\"WARP-E0132\",\"reason\":\"not implemented yet\"}]}",
    );

    let output = warpboot(&[
        "coverage",
        "--baseline",
        &spec.path("baseline.json"),
        &spec.root(),
    ]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stdout(&output).contains(
            "WARP-E0132 effect-not-declared: in the baseline but now has a case; remove its entry"
        ),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_code_of_the_four_classes_with_a_case_exits_0() {
    let spec = Tree::new("coverage-complete");
    spec.write(
        "docs/diagnostics.json",
        &catalog(&[("WARP-E0132", "effect-not-declared")]),
    );
    spec.write("tests/0132-effect-not-declared/a.warp", "module a\n");
    spec.write(
        "tests/0132-effect-not-declared/expected.json",
        "{\"contract\":\"3.2.0\",\"diagnostics\":[{\"code\":\"WARP-E0132\"}]}",
    );
    spec.write("baseline.json", "{\"codes\":[]}");

    let output = warpboot(&[
        "coverage",
        "--baseline",
        &spec.path("baseline.json"),
        &spec.root(),
    ]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("1 of 1 codes in classes 1-4 have a case"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_baseline_flag_needs_a_file() {
    let output = warpboot(&["coverage", "--baseline"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("`--baseline` needs a file"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn coverage_needs_a_specification() {
    let output = warpboot(&["coverage"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("needs a specification checkout"),
        "{}",
        stderr(&output)
    );
}

/// A catalog holding the given codes, in the shape `warp`'s `docs/diagnostics.json` has.
fn catalog(codes: &[(&str, &str)]) -> String {
    let entries: Vec<String> = codes
        .iter()
        .map(|(code, template)| {
            format!(
                "{{\"code\":\"{code}\",\"severity\":\"error\",\"template\":\"{template}\",\
                 \"params\":[],\"fix\":false,\
                 \"governed_by\":[{{\"document\":\"model.md\",\"sections\":\"§9\"}}]}}"
            )
        })
        .collect();
    format!("{{\"codes\":[{}]}}", entries.join(","))
}
