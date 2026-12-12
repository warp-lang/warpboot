//! The bootstrap compiler for Warp.
//!
//! `warpboot` implements the [toolchain contract] for the subset of Warp that
//! `warpc` needs. This crate speaks the contract's command line and records the
//! specification commit it implements against; the parser, checker, and
//! evaluator follow in later milestones.
//!
//! [toolchain contract]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

pub mod canonical;
pub mod check;
pub mod cli;
pub mod contract;
pub mod corpus;
pub mod coverage;
pub mod decode;
pub mod diagnostic;
pub mod files;
pub mod fixcheck;
pub mod identity;
pub mod lexer;
pub mod merge_check;
pub mod package;
pub mod parser;
pub mod patch;
pub mod printer;
pub mod records;
pub mod references;
pub mod rpc;
pub mod spec;
pub mod tree;
pub mod types;

use std::ffi::OsString;
use std::process::ExitCode;

/// Runs the compiler with `args`, returning the process's exit status.
///
/// Exit codes are the contract's (§9): `0` ok, `1` diagnostics, `2` usage or
/// contract mismatch, `3` incomplete.
pub fn run<I>(args: I) -> ExitCode
where
    I: IntoIterator<Item = OsString>,
{
    match cli::parse(args) {
        Ok(command) => cli::execute(command),
        Err(error) => cli::fail(error),
    }
}
