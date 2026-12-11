//! §5's string literal: the text between its quotes, split into the parts
//! a printer can put back, and each interpolation parsed as an expression
//! of its own.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Parser;
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Token};
use crate::tree::{Expr, StringPart};

impl<'a> Parser<'a> {
    /// The parts of a string literal, with each interpolation parsed as an expression.
    pub(super) fn string_parts(&mut self, token: Token<'a>) -> Vec<StringPart> {
        let inner_from = token.from + 1;
        let inner_to = token.to.saturating_sub(1);
        let inner =
            &self.source[inner_from.min(self.source.len())..inner_to.min(self.source.len())];
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut chars = inner.char_indices().peekable();

        while let Some((offset, character)) = chars.next() {
            let at = inner_from + offset;
            match character {
                '\\' => {
                    let (resolved, taken) = escape(&inner[offset + 1..]);
                    text.push_str(&resolved);
                    for _ in 0..taken {
                        chars.next();
                    }
                }
                '{' if chars.peek().map(|(_, c)| *c) == Some('{') => {
                    chars.next();
                    text.push('{');
                }
                '}' if chars.peek().map(|(_, c)| *c) == Some('}') => {
                    chars.next();
                    text.push('}');
                }
                '{' => {
                    let start = offset + 1;
                    let Some(end) = balanced(inner, start) else {
                        self.report(
                            "WARP-E0020",
                            "unclosed-delimiter",
                            at,
                            token.to,
                            vec![("delimiter", "{".to_owned()), ("at", at.to_string())],
                        );
                        break;
                    };
                    if !text.is_empty() {
                        parts.push(StringPart::Text(std::mem::take(&mut text)));
                    }
                    parts.push(StringPart::Expr(
                        self.interpolated(inner_from + start, &inner[start..end]),
                    ));
                    while let Some((next, _)) = chars.peek() {
                        if *next <= end {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
                other => text.push(other),
            }
        }

        if !text.is_empty() {
            parts.push(StringPart::Text(text));
        }
        parts
    }

    /// An expression inside `{ }`, lexed and parsed on its own.
    fn interpolated(&mut self, base: usize, inner: &str) -> Expr {
        let (tokens, diagnostics) = lexer::lex(self.file, inner);
        for diagnostic in diagnostics {
            self.diagnostics.push(diagnostic.shifted(base));
        }
        let tokens: Vec<Token> = tokens
            .into_iter()
            .map(|token| Token {
                from: token.from + base,
                to: token.to + base,
                ..token
            })
            .collect();

        let mut sub = Parser {
            file: self.file,
            source: self.source,
            tokens: &tokens,
            at: 0,
            diagnostics: Vec::new(),
        };
        sub.skip_trivia();
        let expression = sub.expression();
        self.diagnostics.extend(sub.diagnostics);
        expression
    }
}

/// The index just past the `}` that closes the `{` at `start`, if there is one.
fn balanced(source: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (offset, character) in source[start..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' if depth == 0 => return Some(start + offset),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// One escape, resolved, and how many bytes of the source it consumed.
fn escape(rest: &str) -> (String, usize) {
    let mut chars = rest.char_indices();
    let Some((_, first)) = chars.next() else {
        return (String::new(), 0);
    };

    match first {
        '\\' => ("\\".to_owned(), 1),
        '"' => ("\"".to_owned(), 1),
        'n' => ("\n".to_owned(), 1),
        'r' => ("\r".to_owned(), 1),
        't' => ("\t".to_owned(), 1),
        '0' => ("\0".to_owned(), 1),
        'u' => {
            let Some((brace, '{')) = chars.next() else {
                return (String::new(), 1);
            };
            let digits_start = brace + 1;
            let end = rest[digits_start..].find('}').map(|at| digits_start + at);
            match end.and_then(|end| {
                let digits = &rest[digits_start..end];
                let value = u32::from_str_radix(digits, 16).ok()?;
                Some((char::from_u32(value)?, end))
            }) {
                Some((character, end)) => (character.to_string(), end + 1),
                None => (String::new(), 1),
            }
        }
        _ => (first.to_string(), 0),
    }
}

/// A string's text with its escapes resolved.
pub(super) fn unescape(text: &str, _diagnostics: &mut Vec<Diagnostic>, _at: usize) -> String {
    let inner = text.trim_matches('"');
    let mut out = String::new();
    let mut chars = inner.chars().enumerate();
    while let Some((offset, character)) = chars.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        let (resolved, taken) = escape(&inner[offset + 1..]);
        out.push_str(&resolved);
        for _ in 0..taken {
            chars.next();
        }
    }
    out
}
