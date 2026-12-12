//! Where a diagnostic points: the two spans of [contract §6].
//!
//! A span is one of two things and never both ([decision 0005]): byte offsets
//! into a file's normalized text, or byte offsets into an item's printed form,
//! named by the item's ID. The second exists because a span that pointed into
//! source text would not survive a rename or a move ([identity.md] §8): the
//! offsets are recomputed from the printed form, which is why the printer's
//! offset map — not this module — produces them.
//!
//! `item` is present on a diagnostic exactly when the span is an item's
//! (contract §6), so a client reads the item ID off the span it already has;
//! the pair cannot disagree because the object is built from one [`Span`].
//!
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [decision 0005]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0005-a-span-names-an-item-or-a-file.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use serde_json::{Value, json};

/// The place a diagnostic is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    /// Offsets into a file's normalized text ([files.md] §1), before it became
    /// items or because it never will.
    ///
    /// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
    File {
        /// The path from the package root, `/`-separated.
        file: String,
        /// The first byte of the span.
        from: usize,
        /// One past the last byte of the span.
        to: usize,
    },
    /// Offsets into an item's printed form, and the item they are measured in.
    Item {
        /// The item's ID, `w1:` and 26 characters.
        item: String,
        /// The first byte of the span.
        from: usize,
        /// One past the last byte of the span.
        to: usize,
    },
}

impl Span {
    /// A span into a file.
    pub fn file(file: impl Into<String>, from: usize, to: usize) -> Self {
        Self::File {
            file: file.into(),
            from,
            to,
        }
    }

    /// A span into an item's printed form.
    pub fn item(item: impl Into<String>, from: usize, to: usize) -> Self {
        Self::Item {
            item: item.into(),
            from,
            to,
        }
    }

    /// The file this span names, when it names a file.
    pub fn file_name(&self) -> Option<&str> {
        match self {
            Self::File { file, .. } => Some(file),
            Self::Item { .. } => None,
        }
    }

    /// The item this span names, when it names an item.
    pub fn item_id(&self) -> Option<&str> {
        match self {
            Self::Item { item, .. } => Some(item),
            Self::File { .. } => None,
        }
    }

    /// The span's first byte.
    pub fn from(&self) -> usize {
        match self {
            Self::File { from, .. } | Self::Item { from, .. } => *from,
        }
    }

    /// One past the span's last byte.
    pub fn to(&self) -> usize {
        match self {
            Self::File { to, .. } | Self::Item { to, .. } => *to,
        }
    }

    /// The same span, moved by `base` bytes.
    ///
    /// A string's interpolation is lexed as text of its own, so what comes back
    /// is measured from the start of that text rather than from the file.
    pub fn shifted(&self, base: usize) -> Self {
        let mut shifted = self.clone();
        match &mut shifted {
            Self::File { from, to, .. } | Self::Item { from, to, .. } => {
                *from += base;
                *to += base;
            }
        }
        shifted
    }

    /// The object a client reads: `{ "file" | "item", "from", "to" }` (§6).
    pub fn to_json(&self) -> Value {
        match self {
            Self::File { file, from, to } => json!({ "file": file, "from": from, "to": to }),
            Self::Item { item, from, to } => json!({ "item": item, "from": from, "to": to }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_span_names_a_file_and_no_item() {
        let span = Span::file("lexer/scan.warp", 0, 3);

        assert_eq!(span.file_name(), Some("lexer/scan.warp"));
        assert_eq!(span.item_id(), None);
        assert_eq!(
            span.to_json(),
            json!({ "file": "lexer/scan.warp", "from": 0, "to": 3 })
        );
    }

    #[test]
    fn an_item_span_names_an_item_and_no_file() {
        let span = Span::item("w1:7k3q9r2mx8tb0c4vdh5n6s1pa", 118, 131);

        assert_eq!(span.file_name(), None);
        assert_eq!(span.item_id(), Some("w1:7k3q9r2mx8tb0c4vdh5n6s1pa"));
        assert_eq!(
            span.to_json(),
            json!({ "item": "w1:7k3q9r2mx8tb0c4vdh5n6s1pa", "from": 118, "to": 131 })
        );
    }

    #[test]
    fn shifting_moves_both_bytes_and_keeps_what_the_span_names() {
        assert_eq!(
            Span::file("a.warp", 4, 9).shifted(20),
            Span::file("a.warp", 24, 29)
        );
        assert_eq!(
            Span::item("w1:7k3q", 4, 9).shifted(20),
            Span::item("w1:7k3q", 24, 29)
        );
    }
}
