//! `coverage`: the arguments it takes, and the answer it prints.

use std::path::PathBuf;
use std::process::ExitCode;

use crate::coverage;

use super::{Command, EXIT_DIAGNOSTICS, EXIT_OK, fail, parse_one_path};

/// `warpboot coverage [--contract <version>] <spec>`
#[derive(Debug, PartialEq, Eq)]
pub struct Coverage {
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The specification checkout whose catalog and cases are compared.
    pub spec: PathBuf,
}

pub(super) fn parse_coverage(args: &[String]) -> Result<Command, String> {
    let (contract, spec) = parse_one_path(
        args,
        "coverage",
        "a specification checkout, e.g. `coverage target/spec`",
    )?;

    Ok(Command::Coverage(Coverage { contract, spec }))
}

/// Answers whether every code of classes 1-4 has a case: `0` when each has one or
/// the specification cannot be asked, `1` when one has none. A skip is printed,
/// because a specification that cannot be asked the question is not an answer.
pub(super) fn run_coverage(command: &Coverage) -> ExitCode {
    let report = match coverage::run(&command.spec) {
        Ok(report) => report,
        Err(error) => return fail(error.to_string()),
    };

    println!("{}", report.to_text());

    if report.passes() {
        ExitCode::from(EXIT_OK)
    } else {
        ExitCode::from(EXIT_DIAGNOSTICS)
    }
}
