//! `corpus`: the arguments it takes, and the cases it runs.

use std::path::PathBuf;
use std::process::ExitCode;

use crate::corpus;

use super::{Command, EXIT_DIAGNOSTICS, EXIT_OK, fail, parse_one_path};

/// `warpboot corpus [--contract <version>] <dir>`
#[derive(Debug, PartialEq, Eq)]
pub struct Corpus {
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The directory whose cases are run.
    pub dir: PathBuf,
}

pub(super) fn parse_corpus(args: &[String]) -> Result<Command, String> {
    let (contract, dir, _) = parse_one_path(
        args,
        "corpus",
        "a directory of cases, e.g. `corpus tests`",
        false,
    )?;

    Ok(Command::Corpus(Corpus { contract, dir }))
}

/// Runs every case under the given directory, one JSON object per case (§5).
pub(super) fn run_corpus(corpus: &Corpus) -> ExitCode {
    let run = match corpus::run(&corpus.dir) {
        Ok(run) => run,
        Err(error) => {
            return fail(format!("{}: {error}", display(&corpus.dir)));
        }
    };

    for outcome in &run.outcomes {
        println!("{}", outcome.to_json());
    }

    for mismatch in &run.mismatches {
        eprintln!("warpboot: {}: {}", mismatch.case, mismatch.detail);
    }

    if run.mismatches.is_empty() {
        return ExitCode::from(EXIT_OK);
    }

    eprintln!(
        "warpboot: {} of {} cases differ",
        run.mismatches.len(),
        run.outcomes.len()
    );
    ExitCode::from(EXIT_DIAGNOSTICS)
}

fn display(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
