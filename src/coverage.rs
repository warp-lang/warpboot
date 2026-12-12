//! Whether every catalogued code of the four classes has a case.
//!
//! Milestone 6 exits when every `1xxx`, `2xxx`, `3xxx`, and `4xxx` code in
//! [diagnostics.md] §3 has a case whose expected objects match exactly
//! ([roadmap.md] §3.3). The catalog is [diagnostics.md] §3's machine-readable
//! form, `docs/diagnostics.json`, which `warp`'s own CI checks against the table;
//! a case covers the codes its `expected.json` names, and only those
//! ([corpus.md] §3) — so a case that produces several codes counts for each, and
//! a case's name counts for nothing, whatever it starts with ([corpus.md] §7).
//!
//! The gate is a ratchet. `coverage-baseline.json` lists every code that has no
//! case today with the reason it has none, and the check passes while that list
//! is exactly the set of catalogued codes with no case. A code with no case that
//! the baseline does not name is a new gap and fails; a baseline entry whose
//! code now has a case, or has left the catalog, is stale and fails, so the file
//! cannot rot. An empty baseline is the same statement as milestone 6's first
//! exit criterion, reached one code at a time ([roadmap.md] §3.3).
//!
//! The catalog is not in every pinned specification: `docs/diagnostics.json`
//! arrived after the commit most compilers implement, and a pin that predates it
//! cannot be asked this question. That is a skip, printed with the file it looked
//! for, never a pass.
//!
//! [corpus.md]: https://github.com/warp-lang/warp/blob/main/docs/corpus.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [roadmap.md]: https://github.com/warp-lang/warp/blob/main/docs/roadmap.md

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use serde_json::Value;

use crate::corpus;

/// The classes milestone 6 exits on: `1xxx`, `2xxx`, `3xxx`, and `4xxx`.
pub const CLASSES: [u32; 4] = [1, 2, 3, 4];

/// The committed baseline: every code of the four classes with no case, and why.
///
/// Embedded the way `SPEC.lock` is, so the baseline and the binary that reads it
/// are one commit, and the gate cannot be pointed at a different file by a
/// working directory.
pub const BASELINE: &str = include_str!("../coverage-baseline.json");

/// One catalogued code and the template it carries.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Code {
    /// The code itself, `WARP-E0101` and so on.
    pub code: String,
    /// The template whose name appears in `message.template`.
    pub template: String,
}

/// What the check found.
#[derive(Debug)]
pub struct Report {
    /// Why there is nothing to compare, when the pinned specification does not
    /// carry the catalog.
    pub skipped: Option<String>,
    /// Every code of the four classes, in code order.
    pub catalogued: Vec<Code>,
    /// The catalogued codes no case under `tests/` names.
    pub missing: Vec<Code>,
    /// The uncased codes the baseline does not name: new gaps.
    pub gaps: Vec<Code>,
    /// The baseline entries whose code has a case now, or has left the catalog.
    pub stale: Vec<Stale>,
}

/// A baseline entry that no longer belongs: its code has a case, or it is not
/// catalogued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stale {
    /// The code the baseline names.
    pub code: String,
    /// The template, when the catalog still carries the code.
    pub template: Option<String>,
}

impl Report {
    /// How many of the catalogued codes have a case.
    pub fn covered(&self) -> usize {
        self.catalogued.len() - self.missing.len()
    }

    /// Whether the baseline answers for every code with no case, and names no
    /// code that no longer needs one.
    pub fn passes(&self) -> bool {
        self.gaps.is_empty() && self.stale.is_empty()
    }

    /// The answer as a client reads it: a new gap and a stale entry by code,
    /// then the count. A specification whose catalog is absent says why nothing
    /// was compared.
    pub fn to_text(&self) -> String {
        if let Some(reason) = &self.skipped {
            return format!("skipped: {reason}");
        }

        let mut lines: Vec<String> = self
            .gaps
            .iter()
            .map(|code| {
                format!(
                    "{} {}: no case under tests/ and not in the baseline",
                    code.code, code.template
                )
            })
            .collect();

        lines.extend(self.stale.iter().map(|stale| match &stale.template {
            Some(template) => format!(
                "{} {template}: in the baseline but now has a case; remove its entry",
                stale.code
            ),
            None => format!(
                "{}: in the baseline but not in the catalog; remove its entry",
                stale.code
            ),
        }));

        let mut summary = format!(
            "{} of {} codes in classes 1-4 have a case",
            self.covered(),
            self.catalogued.len()
        );

        if self.passes() {
            if !self.missing.is_empty() {
                summary.push_str("; every code with no case is in the baseline");
            }
        } else {
            summary.push_str(&format!(
                "; new gaps: {}, stale entries: {}",
                self.gaps.len(),
                self.stale.len()
            ));
        }

        lines.push(summary);
        lines.join("\n")
    }
}

/// Checks the specification at `spec` — a checkout of the pinned commit —
/// against the committed baseline.
pub fn run(spec: &Path) -> io::Result<Report> {
    run_against(spec, BASELINE)
}

/// Checks the specification at `spec` against `baseline`, the text of a
/// baseline document.
///
/// `Err` is a specification this cannot be asked of — a catalog that is not the
/// catalog, a case with no `diagnostics` array, a tree with no `tests/` — or a
/// baseline that is not the baseline.
pub fn run_against(spec: &Path, document: &str) -> io::Result<Report> {
    let catalog = spec.join("docs").join("diagnostics.json");

    if !catalog.is_file() {
        return Ok(Report {
            skipped: Some(format!(
                "{} is absent, so the pinned specification does not carry the catalog and no code can be enumerated",
                shown(&catalog)
            )),
            catalogued: Vec::new(),
            missing: Vec::new(),
            gaps: Vec::new(),
            stale: Vec::new(),
        });
    }

    let catalogued = catalogued(&catalog)?;
    let covered = covered(&spec.join("tests"))?;
    let missing: Vec<Code> = catalogued
        .iter()
        .filter(|code| !covered.contains(&code.code))
        .cloned()
        .collect();

    let named = baseline(document)?;
    let gaps = missing
        .iter()
        .filter(|code| !named.contains_key(&code.code))
        .cloned()
        .collect();

    let stale = named
        .iter()
        .filter(|(code, _)| !missing.iter().any(|missing| &missing.code == *code))
        .map(|(code, _)| Stale {
            code: code.clone(),
            template: catalogued
                .iter()
                .find(|catalogued| &catalogued.code == code)
                .map(|catalogued| catalogued.template.clone()),
        })
        .collect();

    Ok(Report {
        skipped: None,
        catalogued,
        missing,
        gaps,
        stale,
    })
}

/// The baseline document: each code with no case, and the reason it has none.
///
/// `Err` is a document whose entries are not codes of the four classes, carry no
/// reason, or name one code twice, because each of those is a baseline that
/// cannot be compared with anything.
fn baseline(text: &str) -> io::Result<BTreeMap<String, String>> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| io::Error::other(format!("the baseline: {error}")))?;
    let Some(entries) = value.get("codes").and_then(Value::as_array) else {
        return Err(io::Error::other("the baseline: no `codes` array"));
    };

    let mut baseline = BTreeMap::new();

    for entry in entries {
        let code = entry
            .get("code")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("the baseline: an entry has no `code` string"))?;
        let reason = entry.get("reason").and_then(Value::as_str).ok_or_else(|| {
            io::Error::other(format!("the baseline: `{code}` has no `reason` string"))
        })?;

        if reason.trim().is_empty() {
            return Err(io::Error::other(format!(
                "the baseline: `{code}` has an empty reason"
            )));
        }

        let Some(class) = class_of(code) else {
            return Err(io::Error::other(format!(
                "the baseline: `{code}` is not `WARP-<W|E|N><four digits>`"
            )));
        };

        if !CLASSES.contains(&class) {
            return Err(io::Error::other(format!(
                "the baseline: `{code}` is not a code of classes 1-4"
            )));
        }

        if baseline
            .insert(code.to_owned(), reason.to_owned())
            .is_some()
        {
            return Err(io::Error::other(format!(
                "the baseline: `{code}` appears twice"
            )));
        }
    }

    Ok(baseline)
}

/// The catalog's codes of the four classes, in code order.
fn catalogued(path: &Path) -> io::Result<Vec<Code>> {
    let text = fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| io::Error::other(format!("{}: {error}", shown(path))))?;
    let Some(entries) = value.get("codes").and_then(Value::as_array) else {
        return Err(io::Error::other(format!(
            "{}: no `codes` array",
            shown(path)
        )));
    };

    let mut codes = Vec::new();

    for entry in entries {
        let code = string(entry, "code", path)?;
        let template = string(entry, "template", path)?;
        let Some(class) = class_of(&code) else {
            return Err(io::Error::other(format!(
                "{}: `{code}` is not `WARP-<W|E|N><four digits>`",
                shown(path)
            )));
        };

        if CLASSES.contains(&class) {
            codes.push(Code { code, template });
        }
    }

    codes.sort();
    Ok(codes)
}

/// One required string field of a catalog entry.
fn string(entry: &Value, field: &str, path: &Path) -> io::Result<String> {
    entry
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            io::Error::other(format!("{}: an entry has no `{field}` string", shown(path)))
        })
}

/// A code's class: the first digit of its number ([diagnostics.md] §2).
///
/// The number is four digits, so `0101` is `1xxx` and `0001` is `0xxx`; the
/// class is `0101 / 100`, which reads the padding the way §2's table does.
fn class_of(code: &str) -> Option<u32> {
    let (prefix, number) = code.split_once('-')?;

    if prefix != "WARP" {
        return None;
    }

    let mut chars = number.chars();
    let letter = chars.next()?;
    let digits: String = chars.collect();

    if !matches!(letter, 'W' | 'E' | 'N')
        || digits.len() != 4
        || !digits.chars().all(|digit| digit.is_ascii_digit())
    {
        return None;
    }

    Some(digits.parse::<u32>().ok()? / 100)
}

/// Every code a case under `tests` names in its `expected.json`.
fn covered(tests: &Path) -> io::Result<BTreeSet<String>> {
    if !tests.is_dir() {
        return Err(io::Error::other(format!(
            "{}: no corpus to read cases from",
            shown(tests)
        )));
    }

    let mut covered = BTreeSet::new();

    for case in corpus::cases(tests)? {
        let expected = case.join("expected.json");

        if expected.is_file() {
            covered.extend(expected_codes(&expected)?);
        }
    }

    Ok(covered)
}

/// The codes one `expected.json` names.
fn expected_codes(path: &Path) -> io::Result<Vec<String>> {
    let text = fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| io::Error::other(format!("{}: {error}", shown(path))))?;
    let Some(list) = value.get("diagnostics").and_then(Value::as_array) else {
        return Err(io::Error::other(format!(
            "{}: no `diagnostics` array",
            shown(path)
        )));
    };

    let mut codes = Vec::new();

    for diagnostic in list {
        let Some(code) = diagnostic.get("code").and_then(Value::as_str) else {
            return Err(io::Error::other(format!(
                "{}: a diagnostic has no `code` string",
                shown(path)
            )));
        };

        codes.push(code.to_owned());
    }

    Ok(codes)
}

/// A path as the corpus writes one, so a message does not depend on the platform.
fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests;
