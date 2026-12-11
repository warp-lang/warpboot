//! The answer `merge-check` gives, as a contract object and as lines.
//!
//! One object per question, the way §5's check has one response (§9). `status`
//! is the contract's vocabulary plus the one word 0004 needs and nothing else
//! carries: `not-applicable`, never a silent pass. `differing` is 0004's "names
//! the item IDs it disagreed about" for the comparison against the merge commit,
//! and `diagnostics` carries the item-span findings that explain an unsound
//! composition in the catalogued codes.
//!
//! [§5]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [§9]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

use serde_json::{Map, Value, json};

use crate::contract;

use super::Tree;

/// The merge is the composition of the two trees.
pub const OK: &str = "ok";
/// The merge is not, and `diagnostics` or `differing` names what disagreed.
pub const ERRORS: &str = "errors";
/// The toolchain could not decide: a tree it was given does not read.
pub const INCOMPLETE: &str = "incomplete";
/// There was nothing to check.
pub const NOT_APPLICABLE: &str = "not-applicable";

/// Where a diagnostic's documentation page lives ([diagnostics.md] §6).
const DOCS: &str = "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/";

/// One item-span diagnostic about a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The catalogued code.
    pub code: &'static str,
    /// The template name the code carries, never a sentence.
    pub template: &'static str,
    /// The item the finding is about.
    pub item: String,
    /// The module it is in.
    pub module: String,
    /// Its name, for the line a person reads.
    pub name: String,
    /// The first byte of its printed form.
    pub from: usize,
    /// One past the last byte of its printed form.
    pub to: usize,
    /// The other items a reviewer needs, each with its own span.
    pub related: Vec<Related>,
}

/// Another item a finding points at ([contract §6]).
///
/// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// The item named.
    pub item: String,
    /// The first byte of its printed form.
    pub from: usize,
    /// One past the last byte of its printed form.
    pub to: usize,
}

/// One place the composed state and the merge commit's tree disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// The module.
    pub module: String,
    /// The item, or `None` when the disagreement is the module itself.
    pub item: Option<String>,
}

/// What `merge-check` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// [`OK`], [`ERRORS`], [`INCOMPLETE`], or [`NOT_APPLICABLE`].
    pub status: &'static str,
    /// The revision of the merge base `O`.
    pub common: Option<String>,
    /// The revision of the merge's first parent `A`.
    pub ours: Option<String>,
    /// The revision of the merge's second parent `B`.
    pub theirs: Option<String>,
    /// The revision of the tree the merge produced.
    pub merge: Option<String>,
    /// The revision the structural composition produces.
    pub merged: Option<String>,
    /// Why an unsound composition is unsound.
    pub diagnostics: Vec<Finding>,
    /// Where the composition and the merge commit's tree disagree.
    pub differing: Vec<Difference>,
    /// What could not be read, and why.
    pub incomplete: Vec<(String, String)>,
    /// Why there was nothing to check, when there was not.
    pub because: Option<&'static str>,
}

impl Answer {
    /// An answer that has not decided anything yet.
    ///
    /// All four revisions are computed under the merge base's package name, so
    /// they are comparable: a checkout directory names a package when no
    /// manifest does, and a worktree's directory is not the same on both sides
    /// of a merge.
    pub(crate) fn new(common: &Tree, ours: &Tree, theirs: &Tree, merge: &Tree) -> Self {
        let name = &common.name;
        Self {
            status: OK,
            common: Some(common.revision(name)),
            ours: Some(ours.revision(name)),
            theirs: Some(theirs.revision(name)),
            merge: Some(merge.revision(name)),
            merged: None,
            diagnostics: Vec::new(),
            differing: Vec::new(),
            incomplete: Vec::new(),
            because: None,
        }
    }

    /// The hosting provider produced no merge commit, so there is nothing to check.
    pub(crate) fn no_merge_commit() -> Self {
        Self {
            because: Some("no merge result was given, so there was nothing to check"),
            ..Self::empty(NOT_APPLICABLE)
        }
    }

    /// Something the question needs did not read, so the toolchain cannot decide.
    pub(crate) fn could_not_decide(incomplete: Vec<(String, String)>) -> Self {
        Self {
            incomplete,
            ..Self::empty(INCOMPLETE)
        }
    }

    /// The same answer, with nothing to check and the trees it read to say so.
    pub(crate) fn checked_nothing(mut self) -> Self {
        self.status = NOT_APPLICABLE;
        self.because = Some("the trees hold no Warp item, so there was nothing to check");
        self
    }

    fn empty(status: &'static str) -> Self {
        Self {
            status,
            common: None,
            ours: None,
            theirs: None,
            merge: None,
            merged: None,
            diagnostics: Vec::new(),
            differing: Vec::new(),
            incomplete: Vec::new(),
            because: None,
        }
    }

    /// The object a client reads.
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("op".to_owned(), json!("merge-check"));
        object.insert("contract".to_owned(), json!(contract::CONTRACT));
        object.insert("status".to_owned(), json!(self.status));
        object.insert("common".to_owned(), optional(&self.common));
        object.insert("ours".to_owned(), optional(&self.ours));
        object.insert("theirs".to_owned(), optional(&self.theirs));
        object.insert("merge".to_owned(), optional(&self.merge));
        object.insert("merged".to_owned(), optional(&self.merged));
        object.insert(
            "diagnostics".to_owned(),
            Value::Array(self.diagnostics.iter().map(Finding::to_json).collect()),
        );
        object.insert(
            "differing".to_owned(),
            Value::Array(
                self.differing
                    .iter()
                    .map(|difference| {
                        json!({ "module": difference.module, "item": difference.item })
                    })
                    .collect(),
            ),
        );
        object.insert(
            "incomplete".to_owned(),
            Value::Array(
                self.incomplete
                    .iter()
                    .map(|(path, because)| json!({ "path": path, "because": because }))
                    .collect(),
            ),
        );
        if let Some(because) = self.because {
            object.insert("because".to_owned(), json!(because));
        }
        Value::Object(object)
    }

    /// The lines a person reads when the client did not ask for JSON.
    pub fn to_text(&self) -> String {
        let mut lines = Vec::new();
        match self.status {
            NOT_APPLICABLE => {
                lines.push(format!(
                    "not applicable: {}",
                    self.because.unwrap_or("there was nothing to check")
                ));
            }
            INCOMPLETE => {
                lines.push("the toolchain could not decide:".to_owned());
                for (path, because) in &self.incomplete {
                    lines.push(format!("  {path}: {because}"));
                }
            }
            _ => {
                lines.extend(self.diagnostics.iter().map(Finding::to_line));
                for difference in &self.differing {
                    match &difference.item {
                        Some(item) => lines.push(format!(
                            "{}: the merge is not this item's composition ({item})",
                            difference.module
                        )),
                        None => lines.push(format!(
                            "{}: the merge has a different set of modules",
                            difference.module
                        )),
                    }
                }
                if self.status == OK {
                    lines.push("the merge is the composition of its two trees".to_owned());
                }
                if let Some(merged) = &self.merged {
                    lines.push(format!("composed revision {merged}"));
                }
            }
        }
        lines.push(format!("status: {}", self.status));
        lines.join("\n")
    }
}

impl Finding {
    /// The item changed on both sides, so the later edit's expectation is gone.
    pub(crate) fn conflict(module: &str, id: &str, name: &str, span: (usize, usize)) -> Self {
        Self::new("WARP-E0502", "expectation-mismatch", module, id, name, span)
    }

    /// The edit names an ID no item has.
    pub(crate) fn unknown(module: &str, id: &str, name: &str) -> Self {
        Self::new("WARP-E0501", "unknown-item", module, id, name, (0, 0))
    }

    /// An item's kind and name are already taken in its module.
    pub(crate) fn name_in_use(module: &str, id: &str, name: &str, span: (usize, usize)) -> Self {
        Self::new("WARP-E0505", "name-in-use", module, id, name, span)
    }

    /// A retired item is still named by a surviving one.
    pub(crate) fn still_referenced(
        module: &str,
        id: &str,
        name: &str,
        span: (usize, usize),
    ) -> Self {
        Self::new(
            "WARP-E0507",
            "item-still-referenced",
            module,
            id,
            name,
            span,
        )
    }

    fn new(
        code: &'static str,
        template: &'static str,
        module: &str,
        id: &str,
        name: &str,
        (from, to): (usize, usize),
    ) -> Self {
        Self {
            code,
            template,
            item: id.to_owned(),
            module: module.to_owned(),
            name: name.to_owned(),
            from,
            to,
            related: Vec::new(),
        }
    }

    /// The object of [contract §6] with an item span ([decision 0005]).
    ///
    /// The span covers the item as the refused side prints it: a finding about
    /// two divergent trees cannot be exact in both, and the side whose edit was
    /// refused is the one a client would retry from.
    ///
    /// [decision 0005]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0005-a-span-names-an-item-or-a-file.md
    pub fn to_json(&self) -> Value {
        let span =
            |item: &str, from: usize, to: usize| json!({ "item": item, "from": from, "to": to });
        json!({
            "code": self.code,
            "severity": "error",
            "item": self.item,
            "span": span(&self.item, self.from, self.to),
            "message": { "template": self.template, "params": {} },
            "docs": format!("{DOCS}{}.md", self.code),
            "related": self
                .related
                .iter()
                .map(|related| span(&related.item, related.from, related.to))
                .collect::<Vec<Value>>(),
        })
    }

    /// The one line a person reads.
    pub fn to_line(&self) -> String {
        let related = if self.related.is_empty() {
            String::new()
        } else {
            let items: Vec<&str> = self.related.iter().map(|r| r.item.as_str()).collect();
            format!("; named by {}", items.join(", "))
        };
        format!(
            "{} {}: {} `{}` in {}{related}",
            self.code, self.template, self.item, self.name, self.module
        )
    }
}

/// A revision, or `null` when the answer has none.
fn optional(value: &Option<String>) -> Value {
    value
        .as_ref()
        .map_or(Value::Null, |revision| json!(revision))
}
