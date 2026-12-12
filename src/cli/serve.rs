//! `serve`: the arguments it takes, and the session it runs.

use std::process::ExitCode;

use crate::rpc;

use super::{Command, fail};

/// `warpboot serve [--contract <version>]`
#[derive(Debug, PartialEq, Eq)]
pub struct Serve {
    /// The contract version the client was written against.
    pub contract: Option<String>,
}

pub(super) fn parse_serve(args: &[String]) -> Result<Command, String> {
    let mut serve = Serve { contract: None };

    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--contract" => {
                serve.contract = Some(
                    args.next()
                        .ok_or("`--contract` needs a version, e.g. `--contract 1.0.0`")?
                        .clone(),
                );
            }
            other => return Err(format!("unknown option `{other}`")),
        }
    }

    Ok(Command::Serve(serve))
}

/// Runs the session on stdin and stdout.
pub(super) fn run() -> ExitCode {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    match rpc::serve(stdin.lock(), stdout.lock()) {
        Ok(exit) => ExitCode::from(exit),
        Err(error) => fail(format!("the session ended: {error}")),
    }
}
