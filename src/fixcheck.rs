//! The fix property: applying an offered fix stops its own diagnostic.
//!
//! [Contract §6] makes `fix` a promise — "applying every edit in a fix, against
//! the revision the diagnostic was reported on, produces a tree for which that
//! diagnostic no longer fires" — and [diagnostics.md] §4 makes a code that
//! cannot promise it say why it offers none. This module checks the promise over
//! the corpus: for every diagnostic whose expected object offers a fix, the
//! fix's edits are applied through [`patch`] against a copy of the case, all or
//! nothing, the case is re-checked the way [`corpus`] reads it, and the code is
//! judged.
//!
//! A fix is only proved when it is *exercised*: the code must fire on the case
//! before the fix, be gone after it, and no code may appear that the case did
//! not report. A fix the current checker cannot see fire has not been tested,
//! and this says so rather than passing.
//!
//! The expected file is the claim, so a case is read the way [corpus.md] §3
//! writes it: no manifest, no `ids/`, item IDs as its text derives them.
//!
//! [Contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::corpus;
use crate::package::Package;
use crate::patch;

/// The file a case's expectation is written in ([corpus.md] §1).
///
/// [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md
const EXPECTED: &str = "expected.json";

/// One fix the corpus offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// The case, named as [`corpus`] names it: `tests/0001-bad-escape`.
    pub case: String,
    /// The code the fix was offered for.
    pub code: String,
    /// The fix's title, or empty when its object gives none.
    pub title: String,
}

impl Offered {
    fn line(&self) -> String {
        if self.title.is_empty() {
            format!("{}: {}", self.case, self.code)
        } else {
            format!("{}: {} ({})", self.case, self.code, self.title)
        }
    }
}

/// One fix that is not honest, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The fix that failed.
    pub fix: Offered,
    /// What went wrong: the refusal, the code that still fires, or the code that
    /// appeared.
    pub because: String,
}

impl Failure {
    /// One line, so a failing run names the case, the code, and the reason.
    pub fn line(&self) -> String {
        format!("{}: {}", self.fix.line(), self.because)
    }
}

/// What the property did, over one corpus root.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// How many cases were read.
    pub cases: usize,
    /// Every fix the corpus offers, in case and diagnostic order.
    pub offered: Vec<Offered>,
    /// The offered fixes the property could not prove.
    pub failures: Vec<Failure>,
    /// How many offered fixes the property proved.
    proved: usize,
}

impl Report {
    /// How many fixes the corpus offers.
    pub fn fixes(&self) -> usize {
        self.offered.len()
    }

    /// How many fixes the property proved.
    pub fn proved(&self) -> usize {
        self.proved
    }

    /// Why the property had nothing to run on, when the corpus offers no fix.
    ///
    /// Nothing to apply is not a pass: a test that asserts nothing is worse than
    /// no test, so the caller states this reason rather than reporting success.
    pub fn skipped(&self) -> Option<String> {
        (self.offered.is_empty() && self.failures.is_empty()).then(|| {
            format!(
                "nothing to run on: {} case(s) under the root, and none whose expected file \
                 offers a fix. Contract §6 gives a file-level diagnostic no fix, so no case can \
                 offer one until the check that reads a case emits a diagnostic about an item",
                self.cases
            )
        })
    }

    /// Every failure, one per line.
    pub fn lines(&self) -> String {
        let mut text = String::new();
        for failure in &self.failures {
            text.push_str(&failure.line());
            text.push('\n');
        }
        text
    }
}

/// Runs the property over every case under `root`.
pub fn run(root: &Path) -> io::Result<Report> {
    let mut report = Report::default();

    for case in corpus::cases(root)? {
        report.cases += 1;

        let expected = case.join(EXPECTED);
        if !expected.is_file() {
            continue;
        }

        let name = corpus::case_name(root, &case);
        let text = fs::read_to_string(&expected)?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| io::Error::other(format!("{}: {error}", expected.display())))?;

        for diagnostic in value
            .get("diagnostics")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(fix) = diagnostic.get("fix") else {
                continue;
            };
            let code = diagnostic
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();

            let Some(fixes) = fix.as_array() else {
                report.failures.push(Failure {
                    fix: Offered {
                        case: name.clone(),
                        code,
                        title: String::new(),
                    },
                    because: "its `fix` is not a list of fixes".to_owned(),
                });
                continue;
            };

            for fix in fixes {
                let offered = Offered {
                    case: name.clone(),
                    code: code.clone(),
                    title: title_of(fix),
                };

                match prove(&case, &code, fix) {
                    Ok(()) => report.proved += 1,
                    Err(because) => report.failures.push(Failure {
                        fix: offered.clone(),
                        because,
                    }),
                }

                report.offered.push(offered);
            }
        }
    }

    Ok(report)
}

fn title_of(fix: &Value) -> String {
    fix.get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Applies one fix against a copy of its case and judges the result.
fn prove(case: &Path, code: &str, fix: &Value) -> Result<(), String> {
    if code.is_empty() {
        return Err("the diagnostic that offers this fix names no `code`".to_owned());
    }

    let edits = fix
        .get("edits")
        .and_then(Value::as_array)
        .ok_or_else(|| "its fix carries no `edits` array".to_owned())?;
    if edits.is_empty() {
        return Err("its fix carries no edits, so applying it changes nothing".to_owned());
    }

    let before = codes(case).map_err(|error| format!("the case could not be read: {error}"))?;
    let after = after_the_fix(case, edits)?;

    judge(code, &before, &after)
}

/// The codes the case reports once every edit of `edits` has been applied.
fn after_the_fix(case: &Path, edits: &[Value]) -> Result<Vec<String>, String> {
    let (scratch, copy) =
        Scratch::new(case).map_err(|error| format!("the case could not be copied: {error}"))?;

    let revision = Package::read(&copy)
        .map_err(|error| format!("the case could not be read as a package: {error}"))?
        .revision();
    let object = json!({ "revision": revision, "edits": edits });
    let request = patch::request(&object)
        .map_err(|malformed| format!("its fix's edits are not a §4 patch: {malformed}"))?;

    let outcome = patch::apply(&copy, &request)
        .map_err(|error| format!("the fix's patch could not be applied: {error}"))?;
    if !outcome.applied() {
        return Err(match outcome.rejections.first() {
            Some(rejection) => format!(
                "the fix's patch was refused: {} at edit {}",
                rejection.code, rejection.edit
            ),
            None => "the fix's patch was refused".to_owned(),
        });
    }

    let after =
        codes(&copy).map_err(|error| format!("the fixed case could not be read: {error}"))?;
    drop(scratch);
    Ok(after)
}

/// The judgement the property makes about one fix.
///
/// A fix is honest when its code fired before it, does not fire after it, and
/// takes no new code with it. Any of the three wrong is a failure, and each says
/// which.
fn judge(code: &str, before: &[String], after: &[String]) -> Result<(), String> {
    if !before.iter().any(|found| found == code) {
        return Err(format!(
            "{code} does not fire on the case, so the fix is not exercised"
        ));
    }

    if after.iter().any(|found| found == code) {
        return Err(format!("{code} still fires after the fix"));
    }

    if let Some(appeared) = after
        .iter()
        .find(|found| !before.iter().any(|before| &before == found))
    {
        return Err(format!(
            "the fix makes {appeared} fire, which the case did not report"
        ));
    }

    Ok(())
}

/// Every code a case reports.
fn codes(case: &Path) -> io::Result<Vec<String>> {
    Ok(corpus::diagnose_case(case)?
        .iter()
        .filter_map(|diagnostic| diagnostic.get("code").and_then(Value::as_str))
        .map(str::to_owned)
        .collect())
}

/// A copy of one case, removed when it goes out of scope.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    /// Copies `case` to a fresh directory, under the case's own name because a
    /// case's package name is its directory's ([corpus.md] §1).
    ///
    /// [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md
    fn new(case: &Path) -> io::Result<(Self, PathBuf)> {
        let stem = case
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let root = std::env::temp_dir().join(format!(
            "warpboot-fix-{stem}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root)?;

        let copy = root.join(&stem);
        copy_tree(case, &copy)?;
        Ok((Self { root }, copy))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }

    fs::copy(from, to).map(|_| ())
}

#[cfg(test)]
mod tests;
