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
    assert!(text.contains("contract 1.0.0"), "{text}");
    assert!(text.contains("spec 2d4799a"), "{text}");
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
    assert_eq!(hello["result"]["contract"], "1.0.0");
    assert_eq!(hello["result"]["language"], "0.1.0");
}

#[test]
fn a_contract_it_does_not_speak_exits_2_without_answering() {
    let output = serve(&["--contract", "2.0.0"], "");

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("2.0.0"), "{}", stderr(&output));
}

#[test]
fn serve_refuses_a_major_from_the_client_with_an_error_object() {
    let output = serve(
        &[],
        r#"{"jsonrpc":"2.0","id":9,"method":"initialize","params":{"contract":"3.1.0"}}"#,
    );

    assert_eq!(output.status.code(), Some(2));
    let answer: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("a JSON object");
    assert_eq!(answer["error"]["code"], -32001);
}

#[test]
fn check_says_plainly_that_it_has_nothing_to_run_yet() {
    let output = warpboot(&["check", "--json"]);

    assert_eq!(output.status.code(), Some(3));
    assert!(stderr(&output).contains("M1"), "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("a JSON object");
    assert_eq!(report["error"]["code"], "not-implemented");
    assert_eq!(report["contract"], "1.0.0");
}
