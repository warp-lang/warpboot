//! The command line: the contract's commands, its exit codes, and nothing else.
//!
//! The CLI is a subset of `serve` ([toolchain-api.md] §9): every answer the CLI
//! gives must be reproducible through the session with the same revision, which
//! is why both go through the same command parsing and the same version check.
//!
//! One file per subcommand, in the directory beside this one: `parse` and
//! `execute` dispatch, and each command's arguments and its runner live together.
//!
//! [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

mod check;
mod corpus;
mod coverage;
mod merge_check;
mod serve;

pub use check::Check;
pub use corpus::Corpus;
pub use coverage::Coverage;
pub use merge_check::MergeCheck;
pub use serve::Serve;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::contract;

use check::{parse_check, run_check};
use corpus::{parse_corpus, run_corpus};
use coverage::{parse_coverage, run_coverage};
use merge_check::{parse_merge_check, run_merge_check};
use serve::parse_serve;

/// Everything succeeded and the tree has no diagnostics (contract §9).
pub const EXIT_OK: u8 = 0;
/// The tree has diagnostics.
pub const EXIT_DIAGNOSTICS: u8 = 1;
/// The command line was wrong, or the client asked for a contract we do not speak.
pub const EXIT_USAGE: u8 = 2;
/// Something the request depended on could not be checked.
pub const EXIT_INCOMPLETE: u8 = 3;

/// What the compiler was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Print the versions this compiler speaks.
    Version,
    /// Print what the compiler can do.
    Help,
    /// Check the tree at the given paths, or here.
    Check(Check),
    /// Run the long-lived session on stdin and stdout.
    Serve(Serve),
    /// Run the corpus under a directory ([corpus.md] §5).
    ///
    /// [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md
    Corpus(Corpus),
    /// Whether a merge is the merge of the two trees it joined ([decision 0004]).
    ///
    /// [decision 0004]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0004-merges-are-verified-not-performed.md
    MergeCheck(MergeCheck),
    /// Whether every code of classes 1-4 has a case ([roadmap.md] §3.3).
    ///
    /// [roadmap.md]: https://github.com/warp-lang/warp/blob/main/docs/roadmap.md
    Coverage(Coverage),
}

/// Reads `args` into a [`Command`], or explains why it cannot.
pub fn parse<I>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = OsString>,
{
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();

    let Some((command, rest)) = args.split_first() else {
        return Ok(Command::Help);
    };

    match command.as_str() {
        "version" | "--version" | "-V" => Ok(Command::Version),
        "help" | "--help" | "-h" => Ok(Command::Help),
        "check" => parse_check(rest),
        "serve" => parse_serve(rest),
        "corpus" => parse_corpus(rest),
        "coverage" => parse_coverage(rest),
        "merge-check" => parse_merge_check(rest),
        other => Err(format!("unknown command `{other}`")),
    }
}

/// Runs a parsed command.
pub fn execute(command: Command) -> ExitCode {
    match command {
        Command::Version => {
            print_version();
            ExitCode::from(EXIT_OK)
        }
        Command::Help => {
            print_help();
            ExitCode::from(EXIT_OK)
        }
        Command::Check(check) => {
            if let Some(asked) = &check.contract {
                if let Err(why) = contract::accept_contract(asked) {
                    return fail(why.to_string());
                }
            }
            run_check(&check)
        }
        Command::Corpus(corpus) => {
            if let Some(asked) = &corpus.contract {
                if let Err(why) = contract::accept_contract(asked) {
                    return fail(why.to_string());
                }
            }
            run_corpus(&corpus)
        }
        Command::MergeCheck(command) => {
            if let Some(asked) = &command.contract {
                if let Err(why) = contract::accept_contract(asked) {
                    return fail(why.to_string());
                }
            }
            run_merge_check(&command)
        }
        Command::Coverage(command) => {
            if let Some(asked) = &command.contract {
                if let Err(why) = contract::accept_contract(asked) {
                    return fail(why.to_string());
                }
            }
            run_coverage(&command)
        }
        Command::Serve(serve) => {
            if let Some(asked) = &serve.contract {
                if let Err(why) = contract::accept_contract(asked) {
                    return fail(why.to_string());
                }
            }

            serve::run()
        }
    }
}

/// One directory, an optional contract, and — when `allows_baseline` — the
/// baseline file `coverage` may compare against.
fn parse_one_path(
    args: &[String],
    command: &str,
    needed: &str,
    allows_baseline: bool,
) -> Result<(Option<String>, PathBuf, Option<PathBuf>), String> {
    let mut contract = None;
    let mut baseline = None;
    let mut dir = None;

    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--contract" => {
                contract = Some(
                    args.next()
                        .ok_or("`--contract` needs a version, e.g. `--contract 1.0.0`")?
                        .clone(),
                );
            }
            "--baseline" if allows_baseline => {
                baseline = Some(PathBuf::from(args.next().ok_or(
                    "`--baseline` needs a file, e.g. `--baseline coverage-baseline.json`",
                )?));
            }
            "--baseline" => return Err(format!("`{command}` takes no `--baseline`")),
            option if option.starts_with('-') => return Err(format!("unknown option `{option}`")),
            _ if dir.is_some() => {
                return Err(format!("`{command}` runs one directory at a time"));
            }
            path => dir = Some(PathBuf::from(path)),
        }
    }

    let Some(dir) = dir else {
        return Err(format!("`{command}` needs {needed}"));
    };

    Ok((contract, dir, baseline))
}

/// Reports a command line the compiler will not run, and exits `2`.
pub fn fail(error: String) -> ExitCode {
    eprintln!("warpboot: {error}");
    eprintln!("run `warpboot help` for usage");
    ExitCode::from(EXIT_USAGE)
}

fn print_version() {
    println!("warpboot {}", env!("CARGO_PKG_VERSION"));
    println!("language {}", contract::LANGUAGE);
    println!("contract {}", contract::CONTRACT);
    println!("spec {}", crate::spec::pinned_commit());
}

fn print_help() {
    println!("warpboot {}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("usage: warpboot <command> [options]");
    println!();
    println!("commands:");
    println!("  version                      print the versions this compiler speaks");
    println!("  check [--json] [--only <id>]... [path]...");
    println!("                               check the items of the package at a path, or here");
    println!("  serve                        speak JSON-RPC 2.0 over stdin and stdout");
    println!("  corpus <dir>                 run every case of a corpus under a directory");
    println!("  coverage [--baseline <file>] <spec>");
    println!(
        "                               whether every uncased code of classes 1-4 is in the baseline"
    );
    println!("  merge-check <common> <ours> <theirs> [--merge <tree>]");
    println!("                               whether a merge is the merge of its two trees,");
    println!("                               where common is the merge base");
    println!("  help                         print this message");
    println!();
    println!("options:");
    println!("  --contract <version>         the contract version the client was written against");
    println!("  --only <id>                  check one item, and repeat for more");
    println!("  --baseline <file>            the coverage baseline to compare against");
    println!();
    println!("exit codes: 0 ok, 1 diagnostics, 2 usage or contract mismatch, 3 incomplete");
    println!("merge-check: 0 sound or not applicable, 1 not sound, 3 could not decide");
}
