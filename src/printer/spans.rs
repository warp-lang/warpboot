//! Printed text, and where every node in it sits: the printer's offset map.
//!
//! [toolchain-api.md] §6 makes an item diagnostic's span byte offsets into that
//! item's printed form, and [identity.md] §8 says a span is "recomputed from the
//! printed form", because a span that pointed into source text would not survive
//! a rename or a move. So the tree carries no offsets: the printer is the only
//! place they exist, and the only place that knows them without printing twice.
//!
//! A node is named by the path from the root that was printed — a part of the
//! node above, spelled as [grammar.md] §7 spells it, and a position in a list.
//! `items[0].body.statements[2].value.callee` is the callee in the first item's
//! third statement. Offsets are bytes into the text this [`Printed`] carries: the
//! item's own text for `printer::item_with_spans`, the file's for
//! `printer::print_with_spans`. Neither prints twice.
//!
//! [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use std::ops::Range;

/// One step from a node to the node below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A named part of the node above, spelled as `grammar.md` §7 spells it.
    Field(&'static str),
    /// A position in the list its parent names.
    Index(usize),
}

impl Step {
    /// A named part of the node above.
    pub const fn field(name: &'static str) -> Self {
        Self::Field(name)
    }

    /// A position in the list its parent names.
    pub const fn index(at: usize) -> Self {
        Self::Index(at)
    }
}

/// A node's position in the printed tree, from the root that was printed.
pub type NodePath = Vec<Step>;

/// Text, and the byte range every node that produced it occupies.
///
/// Ranges are into [`Printed::text`] and include the parentheses the printer
/// added for a node's position and the remark it put at the end of the node's
/// line, because that is the text the node has there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printed {
    text: String,
    spans: Vec<(NodePath, Range<usize>)>,
}

impl Printed {
    /// An empty text, with no node in it yet.
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// A leaf's text.
    pub(super) fn of(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            spans: Vec::new(),
        }
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text, taking ownership of it.
    pub(super) fn into_text(self) -> String {
        self.text
    }

    /// The byte range the node at `path` occupies in [`Printed::text`], when a
    /// node sits there.
    ///
    /// The empty path is the root: the node the caller asked to print.
    pub fn span(&self, path: impl AsRef<[Step]>) -> Option<Range<usize>> {
        let path = path.as_ref();
        self.spans
            .iter()
            .find(|(at, _)| at.as_slice() == path)
            .map(|(_, range)| range.clone())
    }

    /// Every node and the range it occupies, in the order the printer finished
    /// them: a node's own range follows the ranges of the nodes inside it.
    pub fn spans(&self) -> impl Iterator<Item = (&[Step], &Range<usize>)> {
        self.spans
            .iter()
            .map(|(path, range)| (path.as_slice(), range))
    }

    /// Writes text that is not a node: a keyword, a comma, an indent.
    pub(super) fn write(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Appends `child`, a node at `name` inside this one.
    pub(super) fn field(&mut self, name: &'static str, child: Printed) {
        self.at(&[Step::Field(name)], child);
    }

    /// Appends each of `items` as the list `name`: a node at `name[i]` each, one
    /// comma and one space between.
    pub(super) fn list<T>(
        &mut self,
        name: &'static str,
        items: &[T],
        each: impl FnMut(&T) -> Printed,
    ) {
        self.separated(name, items, ", ", each);
    }

    /// Appends each of `items` as the list `name`, `separator` between them.
    pub(super) fn separated<T>(
        &mut self,
        name: &'static str,
        items: &[T],
        separator: &str,
        mut each: impl FnMut(&T) -> Printed,
    ) {
        for (at, item) in items.iter().enumerate() {
            if at > 0 {
                self.write(separator);
            }
            self.at(&[Step::Field(name), Step::Index(at)], each(item));
        }
    }

    /// Appends `child` at `path` inside this text, moving its offsets.
    ///
    /// A child appended at the empty path is this node rather than one below it,
    /// so its own range is dropped: [`Printed::mark`] records this one.
    pub(super) fn at(&mut self, path: &[Step], child: Printed) {
        let base = self.text.len();
        for (inside, range) in child.spans {
            let mut full = path.to_vec();
            full.extend(inside);
            if full.is_empty() {
                continue;
            }
            self.spans
                .push((full, base + range.start..base + range.end));
        }
        self.write(&child.text);
    }

    /// Records this node's own range: everything written so far.
    pub(super) fn mark(mut self) -> Self {
        let range = 0..self.text.len();
        match self.spans.iter().position(|(path, _)| path.is_empty()) {
            Some(at) => self.spans[at].1 = range,
            None => self.spans.push((NodePath::new(), range)),
        }
        self
    }

    /// Inserts `text` at `at`, moving every node that follows it.
    pub(super) fn insert(&mut self, at: usize, text: &str) {
        self.text.insert_str(at, text);
        let added = text.len();
        for (_, range) in &mut self.spans {
            if range.start >= at {
                range.start += added;
            }
            if range.end >= at {
                range.end += added;
            }
        }
    }
}

/// A node's text with parentheses around it, their bytes counted in the node's
/// own range and in every range inside it.
pub(super) fn parenthesized(node: Printed) -> Printed {
    let mut out = Printed::new();
    out.write("(");
    out.at(&[], node);
    out.write(")");
    out.mark()
}
