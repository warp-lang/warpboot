//! `check`: the arguments it takes, and the answer it prints.

use std::path::PathBuf;
use std::process::ExitCode;

use super::{Command, EXIT_DIAGNOSTICS, EXIT_INCOMPLETE, EXIT_OK};

/// `warpboot check [--json] [--contract <version>] [--only <item>]... [path]...`
#[derive(Debug, PartialEq, Eq)]
pub struct Check {
    /// Write contract objects as JSON lines rather than text.
    pub json: bool,
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The items to check; empty means every item of every package read.
    pub only: Vec<String>,
    /// The paths to check; empty means the current directory.
    pub paths: Vec<PathBuf>,
}

pub(super) fn parse_check(args: &[String]) -> Result<Command, String> {
    let mut check = Check {
        json: false,
        contract: None,
        only: Vec::new(),
        paths: Vec::new(),
    };

    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => check.json = true,
            "--contract" => {
                check.contract = Some(
                    args.next()
                        .ok_or("`--contract` needs a version, e.g. `--contract 1.0.0`")?
                        .clone(),
                );
            }
            "--only" => {
                check.only.push(
                    args.next()
                        .ok_or(
                            "`--only` needs an item ID, e.g. `--only w1:7k3q9r2mx8tb0c4vdh5n6s1pa`",
                        )?
                        .clone(),
                );
            }
            path if path.starts_with('-') => return Err(format!("unknown option `{path}`")),
            path => check.paths.push(PathBuf::from(path)),
        }
    }

    Ok(Command::Check(check))
}

/// Checks a package, or the package of one file, and counts items, not files.
///
/// The answer is one response object (contract §5, §9), whether the client asked
/// for JSON or for lines: a check is a question with one answer.
pub(super) fn run_check(check: &Check) -> ExitCode {
    let roots: Vec<PathBuf> = if check.paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        check.paths.clone()
    };

    let answer = crate::check::run(&crate::check::Request {
        roots,
        only: check.only.clone(),
    });

    if check.json {
        println!("{}", answer.to_json());
    } else {
        for diagnostic in &answer.diagnostics {
            println!("{}", diagnostic.to_line());
        }
        println!(
            "{}: {} items checked, {} diagnostics, {} incomplete",
            answer.status,
            answer.checked,
            answer.diagnostics.len(),
            answer.incomplete.len()
        );
    }

    match answer.status {
        crate::check::ERRORS => ExitCode::from(EXIT_DIAGNOSTICS),
        crate::check::INCOMPLETE => ExitCode::from(EXIT_INCOMPLETE),
        _ => ExitCode::from(EXIT_OK),
    }
}
