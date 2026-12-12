//! The checks a file must pass before it can become a tree.
//!
//! Eight conditions are decided by bytes rather than by syntax ([files.md] §5),
//! and they are the first diagnostics a compiler can produce: a file saved with
//! a byte order mark, a file whose last line lost its newline, a file that is
//! not UTF-8 at all. None of them needs a parser, and all of them need a place
//! that is a file rather than an item, which is what contract 2.0 gives them.
//!
//! One more is decided by the text once there is a tree, and it is the file's for
//! the same reason: a file's `module` declaration must equal the path its
//! location gives it ([files.md] §2).
//!
//! [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Kind, Token};
use crate::parser;
use crate::tree::File;

/// The extension a Warp source file has ([files.md] §1).
pub const EXTENSION: &str = "warp";

/// The manifest that makes a directory a package root ([files.md] §3).
pub const MANIFEST: &str = "warp.toml";

/// Every `.warp` file at or below `path`, sorted so two runs agree.
pub fn collect(path: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    walk(path, &mut files)?;
    files.sort();
    Ok(files)
}

fn walk(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if path.is_file() {
        if path
            .extension()
            .is_some_and(|extension| extension == EXTENSION)
        {
            files.push(path.to_path_buf());
        }
        return Ok(());
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(path)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    entries.sort();

    for entry in entries {
        walk(&entry, files)?;
    }

    Ok(())
}

/// Every diagnostic a file has, given the path a client should see and the
/// module path its location gives it ([files.md] §2).
///
/// File-level checks come first, and lexing follows only if they found nothing:
/// offsets into a file that failed before it became text would be a guess, so a
/// file that is not text is reported once and not read further.
pub fn diagnose(file: &str, derived: &str, bytes: &[u8]) -> Vec<Diagnostic> {
    let mut diagnostics = check(file, bytes);

    if diagnostics.is_empty() {
        if let Ok(source) = std::str::from_utf8(bytes) {
            let (tokens, lexical) = lexer::lex(file, source);
            diagnostics.extend(lexical);

            if diagnostics.is_empty() {
                let (tree, parsed) = parser::parse(file, source, &tokens);
                diagnostics.extend(parsed);
                diagnostics.extend(mismatch(file, derived, &tokens, &tree));
            }
        }
    }

    diagnostics
}

/// The module path a file's location derives: its path from the package root
/// without the extension, with `/` as `::` ([files.md] §2).
///
/// `file` is relative to the root [`package_root`] names, so a file with no
/// manifest above it is its own root and its stem is the whole path
/// ([files.md] §3).
pub fn module_path(file: &str) -> String {
    let without_extension = file.strip_suffix(".warp").unwrap_or(file);
    without_extension.replace('/', "::")
}

/// The package root that holds `path`: the nearest directory at or above it
/// that holds a manifest ([files.md] §3).
///
/// A package is the directory holding `warp.toml`. A location with no manifest
/// above it has no package root, and a file there is its own root, whose module
/// path is its stem. A directory is only the place a client found the files in;
/// it decides no module path.
pub fn package_root(path: &Path) -> Option<PathBuf> {
    let mut at = if path.is_dir() {
        Some(path)
    } else {
        path.parent()
    };

    while let Some(directory) = at {
        if directory.join(MANIFEST).is_file() {
            return Some(directory.to_path_buf());
        }
        at = directory.parent();
    }

    None
}

/// `WARP-E0303` when a file's `module` declaration is not `derived` ([files.md]
/// §2, [types.md] §10).
///
/// The declaration is the file's rather than an item's: [grammar.md] §2 puts
/// `module_decl` outside `items`, and the kinds [identity.md] §2 gives IDs do not
/// include it. So the span is the file's, `item` is absent, and there is no
/// `fix`: the promised repair rewrites a declaration, and contract §4's edits are
/// item-addressed ([decision 0005], and `warpboot#76`'s link to `warp#179`).
///
/// [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
/// [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
/// [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
/// [decision 0005]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0005-a-span-names-an-item-or-a-file.md
pub fn mismatch(
    file: &str,
    derived: &str,
    tokens: &[Token<'_>],
    tree: &File,
) -> Option<Diagnostic> {
    let (from, to) = declaration(tokens)?;
    if tree.module.is_empty() {
        return None;
    }

    let declared = tree.module.join("::");
    if declared == derived {
        return None;
    }

    Some(Diagnostic::with_params(
        "WARP-E0303",
        "module-path-mismatch",
        file,
        from,
        to,
        vec![("declared", declared), ("derived", derived.to_owned())],
    ))
}

/// Where the `module` declaration sits in the file's normalized text.
///
/// A declaration is the keyword and a path ([grammar.md] §2), and a path is
/// identifiers joined by `::`. The range runs from `module` to the last byte of
/// the final segment, and it exists only when the path is whole: a declaration
/// that stops at a token a path cannot continue with is `WARP-E0019`'s mistake,
/// and a range over half of it would let a second code report the same line.
///
/// [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
fn declaration(tokens: &[Token<'_>]) -> Option<(usize, usize)> {
    let mut tokens = tokens
        .iter()
        .skip_while(|token| token.kind == Kind::Newline)
        .peekable();
    let keyword = tokens.next()?;
    if keyword.kind != Kind::Keyword || keyword.text != "module" {
        return None;
    }

    loop {
        while tokens
            .peek()
            .is_some_and(|token| token.kind == Kind::Newline)
        {
            tokens.next();
        }

        let segment = tokens.next().filter(|token| token.kind == Kind::Ident)?;

        match tokens.peek() {
            Some(token) if token.kind == Kind::Punct && token.text == "::" => {
                tokens.next();
            }
            Some(token) if matches!(token.kind, Kind::Newline | Kind::Comment | Kind::Eof) => {
                return Some((keyword.from, segment.to));
            }
            _ => return None,
        }
    }
}

/// Checks one file's bytes, given the path a client should see.
///
/// Order matters. A byte order mark is reported before the encoding, because a
/// file that begins with one is otherwise valid UTF-8 and the mark is the thing
/// that is wrong; and a file that is not text at all is reported once and not
/// examined further, because every later offset would be a guess.
pub fn check(file: &str, bytes: &[u8]) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();

    let body = match bytes.strip_prefix(b"\xef\xbb\xbf") {
        Some(body) => {
            diagnostics.push(Diagnostic::in_file(
                "WARP-E0010",
                "byte-order-mark",
                file,
                0,
                3,
            ));
            body
        }
        None => bytes,
    };

    if let Err(error) = std::str::from_utf8(body) {
        let at = error.valid_up_to();
        let to = (at + 1).min(body.len());
        diagnostics.push(Diagnostic::in_file("WARP-E0009", "not-utf8", file, at, to));
        return diagnostics;
    }

    if body.is_empty() {
        diagnostics.push(Diagnostic::in_file(
            "WARP-E0016",
            "missing-module-declaration",
            file,
            0,
            0,
        ));
        return diagnostics;
    }

    if !body.ends_with(b"\n") {
        diagnostics.push(Diagnostic::in_file(
            "WARP-E0011",
            "missing-final-newline",
            file,
            body.len() - 1,
            body.len(),
        ));
    }

    if let Some(at) = body
        .iter()
        .enumerate()
        .find(|&(at, byte)| *byte == b'\r' && body.get(at + 1) != Some(&b'\n'))
        .map(|(at, _)| at)
    {
        diagnostics.push(Diagnostic::in_file(
            "WARP-E0012",
            "invalid-character",
            file,
            at,
            at + 1,
        ));
    }

    diagnostics
}

/// The path a diagnostic shows: relative to `root` where it can be, with `/`.
pub fn display_path(root: &Path, path: &Path) -> String {
    let shown = path.strip_prefix(root).unwrap_or(path);
    let shown = if shown.as_os_str().is_empty() {
        path.file_name().map(Path::new).unwrap_or(path)
    } else {
        shown
    };
    shown.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(file: &str, bytes: &[u8]) -> Vec<&'static str> {
        check(file, bytes)
            .into_iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    }

    /// Every code `diagnose` reports for a file at `file`.
    fn diagnosed(file: &str, bytes: &[u8]) -> Vec<&'static str> {
        diagnose(file, &module_path(file), bytes)
            .into_iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    }

    /// The source every mismatch test declares into.
    const SCAN: &str = "module lexer::scan\n\nfn one() -> Int {\n    1\n}\n";

    #[test]
    fn a_clean_file_produces_nothing() {
        assert_eq!(codes("a.warp", b"module a\n"), Vec::<&str>::new());
    }

    #[test]
    fn a_byte_order_mark_is_reported() {
        assert_eq!(codes("a.warp", b"\xef\xbb\xbfmodule a\n"), ["WARP-E0010"]);
    }

    #[test]
    fn a_missing_final_newline_is_reported() {
        assert_eq!(codes("a.warp", b"module a"), ["WARP-E0011"]);
    }

    #[test]
    fn a_stray_carriage_return_is_reported() {
        assert_eq!(codes("a.warp", b"module a\r module b\n"), ["WARP-E0012"]);
    }

    #[test]
    fn a_crlf_ending_is_not_a_stray_carriage_return() {
        assert_eq!(codes("a.warp", b"module a\r\n"), Vec::<&str>::new());
    }

    #[test]
    fn bytes_that_are_not_utf8_are_reported_and_stop_the_check() {
        assert_eq!(codes("a.warp", b"module a\n\xff"), ["WARP-E0009"]);
    }

    #[test]
    fn an_empty_file_has_no_module() {
        assert_eq!(codes("a.warp", b""), ["WARP-E0016"]);
    }

    #[test]
    fn a_mark_and_a_missing_newline_are_both_reported() {
        assert_eq!(
            codes("a.warp", b"\xef\xbb\xbfmodule a"),
            ["WARP-E0010", "WARP-E0011"]
        );
    }

    #[test]
    fn a_declaration_that_matches_its_location_is_accepted() {
        assert_eq!(diagnosed("a.warp", b"module a\n"), Vec::<&str>::new());
        assert_eq!(
            diagnosed("check/scan.warp", b"module check::scan\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn a_declaration_that_disagrees_is_the_catalogued_object() {
        let diagnostics = diagnose("check/scan.warp", "check::scan", SCAN.as_bytes());

        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(
            diagnostics[0].to_json(),
            serde_json::json!({
                "code": "WARP-E0303",
                "severity": "error",
                "span": { "file": "check/scan.warp", "from": 0, "to": 18 },
                "message": {
                    "template": "module-path-mismatch",
                    "params": { "declared": "lexer::scan", "derived": "check::scan" }
                },
                "docs": "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0303.md",
                "related": []
            }),
        );
        assert_eq!(&SCAN[0..18], "module lexer::scan");
    }

    #[test]
    fn the_span_is_the_declaration_where_the_file_puts_it() {
        let source = "\nmodule b::c\n\nfn one() -> Int {\n    1\n}\n";
        let diagnostics = diagnose("a.warp", "a", source.as_bytes());

        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        let span = &diagnostics[0].span;
        assert_eq!(
            &source[span.from()..span.to()],
            "module b::c",
            "the span is the declaration, not the file"
        );
    }

    #[test]
    fn a_declaration_with_no_path_is_not_a_mismatch() {
        assert_eq!(diagnosed("a.warp", b"module\n"), ["WARP-E0019"]);
    }
}
