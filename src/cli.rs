//! The command line: the contract's commands, its exit codes, and nothing else.

use std::ffi::OsString;
use std::process::ExitCode;

use crate::contract;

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
}

/// Reads `args` into a [`Command`], or explains why it cannot.
pub fn parse<I>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Command::Help);
    };

    let first = first.to_string_lossy().into_owned();
    match first.as_str() {
        "version" | "--version" | "-V" => Ok(Command::Version),
        "help" | "--help" | "-h" => Ok(Command::Help),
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
    }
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
    println!("usage: warpboot <command>");
    println!();
    println!("commands:");
    println!("  version       print the language and contract versions this compiler speaks");
    println!("  help          print this message");
}
