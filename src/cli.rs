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

use crate::contract;
use crate::corpus;
use crate::coverage;
use crate::merge_check;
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
    /// Whether a merge is the merge of the two trees it joined ([decision 0004]).
    ///
    /// [decision 0004]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0004-merges-are-verified-not-performed.md
    MergeCheck(MergeCheck),
    /// Whether every code of classes 1-4 has a case ([roadmap.md] §3.3).
    ///
    /// [roadmap.md]: https://github.com/warp-lang/warp/blob/main/docs/roadmap.md
    Coverage(Coverage),
}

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

/// `warpboot merge-check <common> <ours> <theirs> [--merge <tree>]`
#[derive(Debug, PartialEq, Eq)]
pub struct MergeCheck {
    /// Write the answer as one JSON object rather than lines.
    pub json: bool,
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The merge base `O`.
    pub common: PathBuf,
    /// One parent of the merge, `A`.
    pub ours: PathBuf,
    /// The other parent, `B`.
    pub theirs: PathBuf,
    /// The merge's result `M`; omitted when there is no merge to check.
    pub merge: Option<PathBuf>,
}

/// `warpboot corpus [--contract <version>] <dir>`
#[derive(Debug, PartialEq, Eq)]
pub struct Corpus {
    /// The contract version the client was written against.
    pub contract: Option<String>,
    /// The directory whose cases are run.
    pub dir: PathBuf,
}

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
        "coverage" => parse_coverage(rest),
        "merge-check" => parse_merge_check(rest),
        other => Err(format!("unknown command `{other}`")),
    }
}

fn parse_check(args: &[String]) -> Result<Command, String> {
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

fn parse_merge_check(args: &[String]) -> Result<Command, String> {
    let mut command = MergeCheck {
        json: false,
        contract: None,
        common: PathBuf::new(),
        ours: PathBuf::new(),
        theirs: PathBuf::new(),
        merge: None,
    };
    let mut trees: Vec<PathBuf> = Vec::new();

    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => command.json = true,
            "--contract" => {
                command.contract = Some(
                    args.next()
                        .ok_or("`--contract` needs a version, e.g. `--contract 1.0.0`")?
                        .clone(),
                );
            }
            "--merge" => {
                command.merge = Some(PathBuf::from(
                    args.next()
                        .ok_or("`--merge` needs a directory, e.g. `--merge .git/pr-merge`")?,
                ));
            }
            option if option.starts_with('-') => return Err(format!("unknown option `{option}`")),
            path => trees.push(PathBuf::from(path)),
        }
    }

    let [common, ours, theirs]: [PathBuf; 3] = trees.try_into().map_err(|trees: Vec<PathBuf>| {
        format!(
            "`merge-check` needs three trees, the merge base and the merge's two parents, and took {}",
            trees.len()
        )
    })?;

    command.common = common;
    command.ours = ours;
    command.theirs = theirs;
    Ok(Command::MergeCheck(command))
}

fn parse_corpus(args: &[String]) -> Result<Command, String> {
    let (contract, dir, _) = parse_one_path(
        args,
        "corpus",
        "a directory of cases, e.g. `corpus tests`",
        false,
    )?;

    Ok(Command::Corpus(Corpus { contract, dir }))
}

fn parse_coverage(args: &[String]) -> Result<Command, String> {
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

            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            match rpc::serve(stdin.lock(), stdout.lock()) {
                Ok(exit) => ExitCode::from(exit),
                Err(error) => fail(format!("the session ended: {error}")),
            }
        }
    }
}

/// Checks a package, or the package of one file, and counts items, not files.
///
/// The answer is one response object (contract §5, §9), whether the client asked
/// for JSON or for lines: a check is a question with one answer.
fn run_check(check: &Check) -> ExitCode {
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

/// Answers whether the merge is the merge of its two trees.
///
/// One answer, whether the client asked for JSON or for lines: `0` when the
/// merge is sound or there was nothing to check, `1` when it is not, `3` when the
/// toolchain could not decide. The four statuses and the three codes are the
/// answer's; this function only maps them to an exit status (contract §9).
fn run_merge_check(command: &MergeCheck) -> ExitCode {
    let answer = merge_check::check(&merge_check::Request {
        common: command.common.clone(),
        ours: command.ours.clone(),
        theirs: command.theirs.clone(),
        merge: command.merge.clone(),
    });

    if command.json {
        println!("{}", answer.to_json());
    } else {
        println!("{}", answer.to_text());
    }

    match answer.status {
        merge_check::ERRORS => ExitCode::from(EXIT_DIAGNOSTICS),
        merge_check::INCOMPLETE => ExitCode::from(EXIT_INCOMPLETE),
        _ => ExitCode::from(EXIT_OK),
    }
}

/// Answers whether every uncased code of classes 1-4 is in the baseline: `0` when
/// the baseline is accurate or the specification cannot be asked, `1` when a new
/// gap or a stale entry remains. A skip is printed, because a specification that
/// cannot be asked the question is not an answer.
fn run_coverage(command: &Coverage) -> ExitCode {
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
