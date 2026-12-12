//! `coverage`: the arguments it takes, and the answer it prints.

use std::path::PathBuf;
use std::process::ExitCode;

use crate::coverage;

use super::{Command, EXIT_DIAGNOSTICS, EXIT_OK, fail, parse_one_path};

/// `warpboot coverage [--contract <version>] [--baseline <file>] <spec>`
#[derive(Debug, PartialEq, Eq)]
pub struct Coverage {
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The specification checkout whose catalog and cases are compared.
    pub spec: PathBuf,
    /// The baseline to compare against; the committed one when absent.
    pub baseline: Option<PathBuf>,
}

pub(super) fn parse_coverage(args: &[String]) -> Result<Command, String> {
    let (contract, spec, baseline) = parse_one_path(
        args,
        "coverage",
        "a specification checkout, e.g. `coverage target/spec`",
        true,
    )?;

    Ok(Command::Coverage(Coverage {
        contract,
        spec,
        baseline,
    }))
}

/// Answers whether every uncased code of classes 1-4 is in the baseline: `0` when
/// the baseline is accurate or the specification cannot be asked, `1` when a new
/// gap or a stale entry remains. A skip is printed, because a specification that
/// cannot be asked the question is not an answer.
pub(super) fn run_coverage(command: &Coverage) -> ExitCode {
    let baseline = match &command.baseline {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => return fail(format!("{}: {error}", display(path))),
        },
        None => coverage::BASELINE.to_owned(),
    };

    let report = match coverage::run_against(&command.spec, &baseline) {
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

fn display(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
