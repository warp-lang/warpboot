//! The command line: the contract's commands, its exit codes, and nothing else.
//!
//! The CLI is a subset of `serve` ([toolchain-api.md] §9): every answer the CLI
//! gives must be reproducible through the session with the same revision, which
//! is why both go through the same command parsing and the same version check.
//!
//! [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::contract;
use crate::corpus;
use crate::files;
use crate::rpc;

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
}

/// `warpboot check [--json] [--contract <version>] [path]...`
#[derive(Debug, PartialEq, Eq)]
pub struct Check {
    /// Write contract objects as JSON lines rather than text.
    pub json: bool,
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The paths to check; empty means the current directory.
    pub paths: Vec<PathBuf>,
}

/// `warpboot corpus [--contract <version>] <dir>`
#[derive(Debug, PartialEq, Eq)]
pub struct Corpus {
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The directory whose cases are run.
    pub dir: PathBuf,
}

/// `warpboot serve [--contract <version>]`
#[derive(Debug, PartialEq, Eq)]
pub struct Serve {
    /// The contract version the client was written against.
    pub contract: Option<String>,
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
        other => Err(format!("unknown command `{other}`")),
    }
}

fn parse_check(args: &[String]) -> Result<Command, String> {
    let mut check = Check {
        json: false,
        contract: None,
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
            path if path.starts_with('-') => return Err(format!("unknown option `{path}`")),
            path => check.paths.push(PathBuf::from(path)),
        }
    }

    Ok(Command::Check(check))
}

fn parse_corpus(args: &[String]) -> Result<Command, String> {
    let mut contract = None;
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
            path if path.starts_with('-') => return Err(format!("unknown option `{path}`")),
            _ if dir.is_some() => {
                return Err("`corpus` runs one directory at a time".to_owned());
            }
            path => dir = Some(PathBuf::from(path)),
        }
    }

    let Some(dir) = dir else {
        return Err("`corpus` needs a directory of cases, e.g. `corpus tests`".to_owned());
    };

    Ok(Command::Corpus(Corpus { contract, dir }))
}

fn parse_serve(args: &[String]) -> Result<Command, String> {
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
        Command::Serve(serve) => {
            if let Some(asked) = &serve.contract {
                if let Err(why) = contract::accept_contract(asked) {
                    return fail(why.to_string());
                }
            }

            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            match rpc::serve(stdin.lock(), stdout.lock()) {
                Ok(exit) => ExitCode::from(exit),
                Err(error) => fail(format!("the session ended: {error}")),
            }
        }
    }
}

/// Checks every file named, or every `.warp` file at or under a path.
///
/// The answer is one response object (contract §5, §9), whether the client asked
/// for JSON or for lines: a check is a question with one answer.
fn run_check(check: &Check) -> ExitCode {
    let roots: Vec<PathBuf> = if check.paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        check.paths.clone()
    };

    let mut files: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut incomplete: Vec<Value> = Vec::new();

    for root in &roots {
        if !root.exists() {
            incomplete.push(json!({ "path": display(root), "because": "no such path" }));
            continue;
        }

        match files::collect(root) {
            Ok(found) => files.extend(found.into_iter().map(|path| (root.clone(), path))),
            Err(error) => {
                incomplete.push(json!({ "path": display(root), "because": error.to_string() }));
            }
        }
    }

    let mut diagnostics = Vec::new();
    for (root, path) in &files {
        let shown = files::display_path(root, path);
        match std::fs::read(path) {
            Ok(bytes) => diagnostics.extend(files::diagnose(&shown, &bytes)),
            Err(error) => {
                incomplete.push(json!({ "path": shown, "because": error.to_string() }));
            }
        }
    }

    let status = if !diagnostics.is_empty() {
        "errors"
    } else if !incomplete.is_empty() {
        "incomplete"
    } else {
        "ok"
    };

    let objects: Vec<Value> = diagnostics
        .iter()
        .map(crate::diagnostic::Diagnostic::to_json)
        .collect();

    if check.json {
        println!(
            "{}",
            json!({
                "contract": contract::CONTRACT,
                "status": status,
                "diagnostics": objects,
                "checked": files.len(),
                "cached": 0,
                "incomplete": incomplete,
            })
        );
    } else {
        for diagnostic in &diagnostics {
            println!("{}", diagnostic.to_line());
        }
        println!(
            "{status}: {} files checked, {} diagnostics, {} unreadable",
            files.len(),
            diagnostics.len(),
            incomplete.len()
        );
    }

    match status {
        "errors" => ExitCode::from(EXIT_DIAGNOSTICS),
        "incomplete" => ExitCode::from(EXIT_INCOMPLETE),
        _ => ExitCode::from(EXIT_OK),
    }
}

fn display(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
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

/// Runs every case under the given directory, one JSON object per case (§5).
fn run_corpus(corpus: &Corpus) -> ExitCode {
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

fn print_help() {
    println!("warpboot {}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("usage: warpboot <command> [options]");
    println!();
    println!("commands:");
    println!("  version                      print the versions this compiler speaks");
    println!("  check [--json] [path]...     check the tree at a path, or here");
    println!("  serve                        speak JSON-RPC 2.0 over stdin and stdout");
    println!("  corpus <dir>                 run every case of a corpus under a directory");
    println!("  help                         print this message");
    println!();
    println!("options:");
    println!("  --contract <version>         the contract version the client was written against");
    println!();
    println!("exit codes: 0 ok, 1 diagnostics, 2 usage or contract mismatch, 3 incomplete");
}
