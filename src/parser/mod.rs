//! The parser: tokens into the canonical tree ([grammar.md] §2–§6).
//!
//! One file per region of the grammar, so a change to one row lands in one
//! file: [items] is §2, [remarks] §2.1, [types] §3, [statements] §4,
//! [expressions] §5 and the [strings] it carries, and [patterns] §6. What
//! every region shares is here: the cursor, the diagnostics, and the recovery
//! that walks off a construct without erasing the rest of the file.
//! [literals] reads the text of a numeric literal.
//!
//! The tree it builds has no spans and no text ([tree.rs]); every diagnostic
//! it reports is about the file's bytes, because the printer that recomputes
//! an item-relative span arrives in milestone 4 and a span is never guessed.
//!
//! Recovery is per item and per statement: a failure is reported, the rest of
//! the construct is skipped, and the walk continues, so one mistake in a file
//! does not erase every later finding.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Kind, Token};
use crate::tree::File;

mod expressions;
mod items;
mod literals;
mod patterns;
mod remarks;
mod statements;
mod strings;
mod types;

/// Parses `source`, which is what a client holding text needs (contract §4's
/// `parse` operation): the tree, and every place the conversion was not exact.
pub fn parse_text(file: &str, source: &str) -> (File, Vec<Diagnostic>) {
    let (tokens, lexical) = lexer::lex(file, source);
    let (tree, parsed) = parse(file, source, &tokens);
    let mut diagnostics = lexical;
    if diagnostics.is_empty() {
        diagnostics = parsed;
    }
    (tree, diagnostics)
}

/// Parses a file from the tokens the lexer produced for `source`.
pub fn parse(file: &str, source: &str, tokens: &[Token]) -> (File, Vec<Diagnostic>) {
    let mut parser = Parser {
        file,
        source,
        tokens,
        at: 0,
        diagnostics: Vec::new(),
    };
    let tree = parser.file();
    (tree, parser.diagnostics)
}

struct Parser<'a> {
    file: &'a str,
    source: &'a str,
    tokens: &'a [Token<'a>],
    at: usize,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    fn report(
        &mut self,
        code: &'static str,
        template: &'static str,
        from: usize,
        to: usize,
        params: Vec<(&'static str, String)>,
    ) {
        self.diagnostics.push(Diagnostic::with_params(
            code, template, self.file, from, to, params,
        ));
    }

    fn unexpected(&mut self, allowed: &[&str]) {
        let token = *self.peek();
        let found = if token.kind == Kind::Eof {
            "the end of the file".to_owned()
        } else {
            token.text.to_owned()
        };
        self.report(
            "WARP-E0019",
            "unexpected-token",
            token.from,
            token.to,
            vec![("allowed", allowed.join(" or ")), ("found", found)],
        );
    }

    fn unclosed(&mut self, delimiter: &str, at: usize) {
        let end = self.source.len();
        self.report(
            "WARP-E0020",
            "unclosed-delimiter",
            at,
            end,
            vec![("delimiter", delimiter.to_owned()), ("at", at.to_string())],
        );
    }

    /// Skips to the next line, which is where the next statement starts.
    fn recover_to_line_end(&mut self) {
        while !matches!(self.peek().kind, Kind::Newline | Kind::Eof) {
            self.bump();
        }
    }

    /// Skips to a token, which closes the construct being abandoned.
    fn recover_to(&mut self, punct: &str) {
        while !self.at_eof() {
            if self.at_punct(punct) {
                self.bump();
                return;
            }
            self.bump();
        }
    }

    /// Skips whatever is left of a failed item, to the next one.
    fn recover(&mut self) {
        self.recover_to_line_end();
        loop {
            if self.at_eof() {
                return;
            }
            self.skip_trivia();
            if self.at_eof() {
                return;
            }
            let starts_item = matches!(
                self.peek().text,
                "pub"
                    | "fn"
                    | "type"
                    | "error"
                    | "const"
                    | "primitive"
                    | "instruction"
                    | "skill"
                    | "example"
            ) && self.starts_line(self.at);
            if starts_item {
                return;
            }
            self.recover_to_line_end();
        }
    }

    fn peek(&self) -> &Token<'a> {
        self.tokens.get(self.at).unwrap_or(&EOF)
    }

    fn previous(&self) -> Token<'a> {
        self.tokens
            .get(self.at.saturating_sub(1))
            .copied()
            .unwrap_or(EOF)
    }

    fn previous_end(&self) -> usize {
        self.previous().to
    }

    fn bump(&mut self) {
        if self.at < self.tokens.len() {
            self.at += 1;
        }
    }

    fn at_eof(&self) -> bool {
        self.peek().kind == Kind::Eof
    }

    fn at_keyword(&self, keyword: &str) -> bool {
        let token = self.peek();
        token.kind == Kind::Keyword && token.text == keyword
    }

    fn at_punct(&self, punct: &str) -> bool {
        let token = self.peek();
        token.kind == Kind::Punct && token.text == punct
    }

    fn at_offset(&self, offset: usize, punct: &str) -> bool {
        self.tokens
            .get(self.at + offset)
            .is_some_and(|token| token.kind == Kind::Punct && token.text == punct)
    }

    fn at_type_ident(&self) -> bool {
        self.peek().kind == Kind::TypeIdent
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        if self.at_keyword(keyword) {
            self.bump();
            return true;
        }
        false
    }

    fn eat_punct(&mut self, punct: &str) -> bool {
        if self.at_punct(punct) {
            self.bump();
            return true;
        }
        false
    }

    fn expect_keyword(&mut self, keyword: &str) -> Option<Token<'a>> {
        if self.at_keyword(keyword) {
            let token = *self.peek();
            self.bump();
            return Some(token);
        }
        self.unexpected(&[&format!("`{keyword}`")]);
        None
    }

    fn expect_punct(&mut self, punct: &str, allowed: &str) -> Option<Token<'a>> {
        if self.at_punct(punct) {
            let token = *self.peek();
            self.bump();
            return Some(token);
        }
        self.unexpected(&[allowed]);
        None
    }

    fn name(&mut self) -> Option<String> {
        if self.peek().kind == Kind::Ident {
            let name = self.peek().text.to_owned();
            self.bump();
            return Some(name);
        }
        self.unexpected(&["a name"]);
        None
    }

    fn type_name(&mut self) -> Option<String> {
        if self.peek().kind == Kind::TypeIdent {
            let name = self.peek().text.to_owned();
            self.bump();
            return Some(name);
        }
        self.unexpected(&["a type name"]);
        None
    }

    /// A path such as `a::b::c`, as a module declaration or a name writes it.
    fn path(&mut self) -> Vec<String> {
        let mut path = Vec::new();
        loop {
            self.skip_newlines();
            match self.name() {
                Some(segment) => path.push(segment),
                None => break,
            }
            if !self.eat_punct("::") {
                break;
            }
        }
        path
    }

    fn diagnostics_sink(&mut self) -> &mut Vec<Diagnostic> {
        &mut self.diagnostics
    }
}

const EOF: Token<'static> = Token {
    kind: Kind::Eof,
    text: "",
    from: 0,
    to: 0,
};

#[cfg(test)]
mod tests;
