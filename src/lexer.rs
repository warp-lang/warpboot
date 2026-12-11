//! The lexer: source text into tokens ([grammar.md] §1).
//!
//! The lexer knows nothing about the tree. It produces tokens with byte spans and
//! the three conditions that are decided before a token stream can be built — a
//! backslash that is not an escape, a string that never closes, a character that
//! is not Warp at all — plus the one R3 rules out entirely, a semicolon.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use crate::diagnostic::Diagnostic;

/// Every keyword the grammar reserves (R4, and the additions in grammar §1.1).
pub const KEYWORDS: &[&str] = &[
    "as",
    "break",
    "const",
    "continue",
    "effect",
    "else",
    "ensures",
    "error",
    "example",
    "fn",
    "for",
    "if",
    "in",
    "instruction",
    "let",
    "match",
    "module",
    "mut",
    "primitive",
    "pub",
    "requires",
    "return",
    "skill",
    "true",
    "false",
    "try",
    "type",
    "while",
];

/// Punctuation, longest first so that `=>` is never read as `=` then `>`.
const PUNCTUATION: &[&str] = &[
    "::", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "!", "<", ">", "+", "-", "*",
    "/", "%", "=", "&", "|", "^", ".", ",", ":", "(", ")", "[", "]", "{", "}",
];

/// What a token is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A reserved word.
    Keyword,
    /// A lower-case identifier.
    Ident,
    /// An upper-case identifier, which names a type or a variant.
    TypeIdent,
    /// `'a`.
    Lifetime,
    /// An integer literal, in any base.
    Int,
    /// A float literal.
    Float,
    /// A string literal, quotes included.
    Text,
    /// Punctuation.
    Punct,
    /// The end of a line, which ends a statement (R3).
    Newline,
    /// A `//` comment, to the end of its line.
    Comment,
    /// The end of the file.
    Eof,
}

/// One token and where it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token<'a> {
    /// What it is.
    pub kind: Kind,
    /// Its text, exactly as written.
    pub text: &'a str,
    /// The byte offset of its first character.
    pub from: usize,
    /// One past its last byte.
    pub to: usize,
}

/// Turns `source` into tokens, and reports what could not be a token.
pub fn lex<'a>(file: &'a str, source: &'a str) -> (Vec<Token<'a>>, Vec<Diagnostic>) {
    let mut lexer = Lexer {
        file,
        source,
        bytes: source.as_bytes(),
        at: 0,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
    };
    lexer.run();
    (lexer.tokens, lexer.diagnostics)
}

struct Lexer<'a> {
    file: &'a str,
    source: &'a str,
    bytes: &'a [u8],
    at: usize,
    tokens: Vec<Token<'a>>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    fn run(&mut self) {
        while let Some(byte) = self.bytes.get(self.at).copied() {
            let start = self.at;
            match byte {
                b'\n' => self.push(Kind::Newline, start, start + 1),
                b' ' | b'\t' | b'\r' => self.at += 1,
                b'/' if self.bytes.get(start + 1) == Some(&b'/') => {
                    while self.bytes.get(self.at).is_some_and(|b| *b != b'\n') {
                        self.at += 1;
                    }
                    self.push(Kind::Comment, start, self.at);
                }
                b';' => {
                    self.report("WARP-E0002", "unexpected-semicolon", start, start + 1);
                    self.at += 1;
                }
                b'"' => self.string(),
                b'0'..=b'9' => self.number(),
                b'\'' => self.lifetime(),
                b'a'..=b'z' | b'_' => self.identifier(),
                b'A'..=b'Z' => self.type_ident(),
                _ => self.punctuation(),
            }
        }

        self.push(Kind::Eof, self.bytes.len(), self.bytes.len());
    }

    fn push(&mut self, kind: Kind, from: usize, to: usize) {
        self.tokens.push(Token {
            kind,
            text: &self.source[from..to],
            from,
            to,
        });
        self.at = to;
    }

    fn report(&mut self, code: &'static str, template: &'static str, from: usize, to: usize) {
        self.diagnostics
            .push(Diagnostic::in_file(code, template, self.file, from, to));
    }

    fn identifier(&mut self) {
        let start = self.at;
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
        {
            self.at += 1;
        }
        let text = &self.source[start..self.at];
        let kind = if KEYWORDS.contains(&text) {
            Kind::Keyword
        } else {
            Kind::Ident
        };
        self.push(kind, start, self.at);
    }

    fn type_ident(&mut self) {
        let start = self.at;
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_alphanumeric())
        {
            self.at += 1;
        }
        self.push(Kind::TypeIdent, start, self.at);
    }

    fn lifetime(&mut self) {
        let start = self.at;
        self.at += 1;
        let body = self.at;
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
        {
            self.at += 1;
        }
        if self.at == body {
            self.at = start;
            self.unknown_character();
            return;
        }
        self.push(Kind::Lifetime, start, self.at);
    }

    fn number(&mut self) {
        let start = self.at;
        let radix_prefix = self.bytes.get(start) == Some(&b'0')
            && matches!(
                self.bytes.get(start + 1),
                Some(b'x') | Some(b'o') | Some(b'b')
            );

        if radix_prefix {
            self.at += 2;
            while self
                .bytes
                .get(self.at)
                .is_some_and(|b| b.is_ascii_hexdigit() || *b == b'_')
            {
                self.at += 1;
            }
            self.push(Kind::Int, start, self.at);
            return;
        }

        let mut float = false;
        self.digits_of(b'0');
        if self.bytes.get(self.at) == Some(&b'.')
            && self
                .bytes
                .get(self.at + 1)
                .is_some_and(|b| b.is_ascii_digit())
        {
            float = true;
            self.at += 1;
            self.digits_of(b'0');
        }
        if matches!(self.bytes.get(self.at), Some(b'e') | Some(b'E')) {
            let mut probe = self.at + 1;
            if matches!(self.bytes.get(probe), Some(b'+') | Some(b'-')) {
                probe += 1;
            }
            if self.bytes.get(probe).is_some_and(|b| b.is_ascii_digit()) {
                float = true;
                self.at = probe;
                self.digits_of(b'0');
            }
        }

        let kind = if float { Kind::Float } else { Kind::Int };
        self.push(kind, start, self.at);
    }

    fn digits_of(&mut self, _zero: u8) {
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_digit() || *b == b'_')
        {
            self.at += 1;
        }
    }

    fn string(&mut self) {
        let start = self.at;
        self.at += 1;

        loop {
            match self.bytes.get(self.at).copied() {
                None | Some(b'\n') => {
                    self.at = self.bytes.len().min(self.line_end(self.at));
                    self.report("WARP-E0018", "unterminated-string", start, self.at);
                    self.push(Kind::Text, start, self.at);
                    return;
                }
                Some(b'"') => {
                    self.at += 1;
                    self.push(Kind::Text, start, self.at);
                    return;
                }
                Some(b'\\') => {
                    let escape = self.at;
                    match self.bytes.get(self.at + 1).copied() {
                        Some(b'u') => {
                            self.at += 2;
                            if self.bytes.get(self.at) != Some(&b'{') {
                                self.report("WARP-E0001", "bad-escape", escape, escape + 2);
                                continue;
                            }
                            self.at += 1;
                            while self
                                .bytes
                                .get(self.at)
                                .is_some_and(|b| b.is_ascii_hexdigit())
                            {
                                self.at += 1;
                            }
                            if self.bytes.get(self.at) != Some(&b'}') {
                                self.report("WARP-E0001", "bad-escape", escape, escape + 2);
                                continue;
                            }
                            self.at += 1;
                        }
                        Some(b'\\' | b'"' | b'n' | b'r' | b't' | b'0') => self.at += 2,
                        _ => {
                            self.at += 2;
                            self.report("WARP-E0001", "bad-escape", escape, escape + 1);
                        }
                    }
                }
                Some(_) => self.at += 1,
            }
        }
    }

    fn line_end(&self, at: usize) -> usize {
        match self.bytes[at..].iter().position(|b| *b == b'\n') {
            Some(offset) => at + offset,
            None => self.bytes.len(),
        }
    }

    fn punctuation(&mut self) {
        let start = self.at;
        for candidate in PUNCTUATION {
            if self.source[start..].starts_with(candidate) {
                self.push(Kind::Punct, start, start + candidate.len());
                return;
            }
        }
        self.unknown_character();
    }

    fn unknown_character(&mut self) {
        let start = self.at;
        let width = self.source[start..]
            .chars()
            .next()
            .map_or(1, char::len_utf8);
        self.at = start + width;
        self.report("WARP-E0017", "unknown-character", start, self.at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<Kind> {
        lex("a.warp", source)
            .0
            .iter()
            .map(|token| token.kind)
            .collect()
    }

    fn texts(source: &str) -> Vec<&str> {
        lex("a.warp", source)
            .0
            .iter()
            .filter(|token| token.kind != Kind::Eof)
            .map(|token| token.text)
            .collect()
    }

    fn codes(source: &str) -> Vec<&'static str> {
        lex("a.warp", source)
            .1
            .into_iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    }

    #[test]
    fn a_definition_lexes_into_its_parts() {
        assert_eq!(
            kinds("fn parse_header(x: U32) -> Header {\n}\n"),
            [
                Kind::Keyword,
                Kind::Ident,
                Kind::Punct,
                Kind::Ident,
                Kind::Punct,
                Kind::TypeIdent,
                Kind::Punct,
                Kind::Punct,
                Kind::TypeIdent,
                Kind::Punct,
                Kind::Newline,
                Kind::Punct,
                Kind::Newline,
                Kind::Eof,
            ]
        );
    }

    #[test]
    fn keywords_are_told_from_identifiers() {
        assert_eq!(texts("fn fnx type Type"), ["fn", "fnx", "type", "Type"]);
        assert_eq!(
            kinds("fn fnx type Type"),
            [
                Kind::Keyword,
                Kind::Ident,
                Kind::Keyword,
                Kind::TypeIdent,
                Kind::Eof
            ]
        );
    }

    #[test]
    fn numbers_keep_their_base_and_lose_nothing() {
        assert_eq!(
            texts("0 1_000 0xff 0b101 0o7 1.5 2e10"),
            ["0", "1_000", "0xff", "0b101", "0o7", "1.5", "2e10"]
        );
        assert_eq!(kinds("1 1.5"), [Kind::Int, Kind::Float, Kind::Eof]);
    }

    #[test]
    fn a_lifetime_is_one_token() {
        assert_eq!(kinds("'a"), [Kind::Lifetime, Kind::Eof]);
        assert_eq!(texts("'a"), ["'a"]);
    }

    #[test]
    fn the_longest_punctuation_wins() {
        assert_eq!(texts("=> == = -> :: :"), ["=>", "==", "=", "->", "::", ":"]);
    }

    #[test]
    fn a_comment_runs_to_the_end_of_its_line() {
        let (tokens, diagnostics) = lex("a.warp", "// hi there\nx");

        assert_eq!(tokens[0].kind, Kind::Comment);
        assert_eq!(tokens[0].text, "// hi there");
        assert_eq!(tokens[1].kind, Kind::Newline);
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn a_string_is_one_token_with_its_escapes() {
        assert_eq!(kinds(r#""a\nb\"c""#), [Kind::Text, Kind::Eof]);
        assert!(codes(r#""a\nb\"c""#).is_empty());
    }

    #[test]
    fn a_bad_escape_is_reported_once() {
        assert_eq!(codes(r#""a\qb""#), ["WARP-E0001"]);
    }

    #[test]
    fn a_string_that_never_closes_is_reported() {
        assert_eq!(codes("let s = \"abc\n"), ["WARP-E0018"]);
    }

    #[test]
    fn a_semicolon_is_not_a_token_and_is_reported() {
        assert_eq!(codes("let x = 1;\n"), ["WARP-E0002"]);
        assert!(!texts("let x = 1;\n").contains(&";"));
    }

    #[test]
    fn a_character_that_is_not_warp_is_reported() {
        assert_eq!(codes("let x = y?\n"), ["WARP-E0017"]);
        assert_eq!(codes("let x = 1 @ 2\n"), ["WARP-E0017"]);
    }

    #[test]
    fn every_token_slices_the_source_it_came_from() {
        let source = "fn f(é: U32) -> Unit {\n}\n";
        let (tokens, diagnostics) = lex("a.warp", source);

        for token in &tokens {
            assert_eq!(&source[token.from..token.to], token.text);
        }
        assert_eq!(diagnostics.len(), 1, "é is not part of Warp");
        assert_eq!(diagnostics[0].code, "WARP-E0017");
    }
}
