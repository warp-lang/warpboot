//! `merge-check`: the arguments it takes, and the answer it prints.

use std::path::PathBuf;
use std::process::ExitCode;

use crate::merge_check;

use super::{Command, EXIT_DIAGNOSTICS, EXIT_INCOMPLETE, EXIT_OK};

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

pub(super) fn parse_merge_check(args: &[String]) -> Result<Command, String> {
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

/// Answers whether the merge is the merge of its two trees.
///
/// One answer, whether the client asked for JSON or for lines: `0` when the
/// merge is sound or there was nothing to check, `1` when it is not, `3` when the
/// toolchain could not decide. The four statuses and the three codes are the
/// answer's; this function only maps them to an exit status (contract §9).
pub(super) fn run_merge_check(command: &MergeCheck) -> ExitCode {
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
