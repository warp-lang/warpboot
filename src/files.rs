//! The checks a file must pass before it can become a tree.
//!
//! Eight conditions are decided by bytes rather than by syntax ([files.md] §5),
//! and they are the first diagnostics a compiler can produce: a file saved with
//! a byte order mark, a file whose last line lost its newline, a file that is
//! not UTF-8 at all. None of them needs a parser, and all of them need a place
//! that is a file rather than an item, which is what contract 2.0 gives them.
//!
//! [files.md]: https://github.com/warp-lang/warp/blob/main/docs/files.md

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::diagnostic::Diagnostic;
use crate::lexer;
use crate::parser;

/// The extension a Warp source file has ([files.md] §1).
pub const EXTENSION: &str = "warp";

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

/// Every diagnostic a file has, given the path a client should see.
///
/// File-level checks come first, and lexing follows only if they found nothing:
/// offsets into a file that failed before it became text would be a guess, so a
/// file that is not text is reported once and not read further.
pub fn diagnose(file: &str, bytes: &[u8]) -> Vec<Diagnostic> {
    let mut diagnostics = check(file, bytes);

    if diagnostics.is_empty() {
        if let Ok(source) = std::str::from_utf8(bytes) {
            let (tokens, lexical) = lexer::lex(file, source);
            diagnostics.extend(lexical);

            if diagnostics.is_empty() {
                diagnostics.extend(parser::parse(file, source, &tokens).1);
            }
        }
    }

    diagnostics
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
}
