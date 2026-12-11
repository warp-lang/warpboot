//! §2.1: doc text, remarks, and the trivia that carries both. A `//` run
//! above an item, with no blank line after it, is that item's doc text; a
//! `//` at the end of a line belongs to the node whose line it is
//! ([decision 0006]); any other `//` is misplaced.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [decision 0006]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0006-a-remark-belongs-to-the-node-it-ends.md

use super::Parser;
use crate::lexer::{Kind, Token};

/// What an item starts with, when what follows a doc run is an item.
const ITEM_KEYWORDS: &[&str] = &[
    "fn",
    "type",
    "error",
    "const",
    "primitive",
    "instruction",
    "skill",
    "example",
];

impl<'a> Parser<'a> {
    /// The doc text above an item: a run of `//` lines with no blank line after it.
    pub(super) fn doc_text(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut probe = self.at;

        while let Some(Token {
            kind: Kind::Comment,
            text,
            ..
        }) = self.tokens.get(probe).copied()
        {
            if !self.starts_line(probe) {
                break;
            }
            lines.push(text.trim_start_matches('/').trim().to_owned());
            probe += 1;

            if self.tokens.get(probe).map(|t| t.kind) != Some(Kind::Newline) {
                lines.clear();
                break;
            }
            probe += 1;
            if self.tokens.get(probe).map(|t| t.kind) == Some(Kind::Newline) {
                lines.clear();
                break;
            }
        }

        if lines.is_empty() {
            return lines;
        }

        let next = self.tokens.get(probe).copied();
        let is_item = match next {
            Some(Token {
                kind: Kind::Keyword,
                text,
                ..
            }) => ITEM_KEYWORDS.contains(&text) || text == "pub",
            _ => false,
        };

        if !is_item {
            return Vec::new();
        }

        self.at = probe;
        lines
    }

    /// Whether the token at `index` is the first on its line.
    pub(super) fn starts_line(&self, index: usize) -> bool {
        match index.checked_sub(1).and_then(|i| self.tokens.get(i)) {
            Some(token) => token.kind == Kind::Newline,
            None => true,
        }
    }

    /// Consumes newlines and comments, classifying each comment (§2.1).
    pub(super) fn skip_trivia(&mut self) {
        loop {
            match self.peek().kind {
                Kind::Newline => self.bump(),
                Kind::Comment => {
                    // Reached only by a comment no node claimed: one that is not
                    // doc text above an item and does not end a line a node owns.
                    let token = *self.peek();
                    self.report(
                        "WARP-E0003",
                        "misplaced-comment",
                        token.from,
                        token.to,
                        Vec::new(),
                    );
                    self.bump();
                }
                _ => break,
            }
        }
    }

    pub(super) fn skip_newlines(&mut self) {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
    }

    /// Whether a comment at the current token ends a line that has code on it.
    fn remark_here(&self) -> bool {
        let line_start = self.source[..self.peek().from]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        self.source[line_start..self.peek().from]
            .trim()
            .is_empty()
            .not()
    }

    /// The remark at the end of the line just parsed, if there is one.
    ///
    /// Called by the node that owns the line, before anything else can consume
    /// the comment ([decision 0006]).
    ///
    /// [decision 0006]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0006-a-remark-belongs-to-the-node-it-ends.md
    pub(super) fn line_remark(&mut self) -> Option<String> {
        if self.peek().kind != Kind::Comment || !self.remark_here() {
            return None;
        }
        let token = *self.peek();
        self.bump();
        Some(token.text.trim_start_matches('/').trim().to_owned())
    }

    /// A remark on a line no node owns is misplaced (§2.1, decision 0006).
    pub(super) fn claim_or_misplace(&mut self, remark: Option<String>) {
        if let Some(remark) = remark {
            self.report(
                "WARP-E0003",
                "misplaced-comment",
                self.previous().from,
                self.previous().to,
                vec![("remark", remark)],
            );
        }
    }
}

trait BoolNot {
    fn not(self) -> bool;
}

impl BoolNot for bool {
    fn not(self) -> bool {
        !self
    }
}
