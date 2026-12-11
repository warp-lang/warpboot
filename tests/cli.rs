//! The command line, exercised the way a client exercises it: as a process.

use std::process::{Command, Output};

fn warpboot(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_warpboot"))
        .args(args)
        .output()
        .expect("warpboot should run")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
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
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown command `frobnicate`"), "{stderr}");
}
