//! The parser's tests, one file per region, so a row that changes and the
//! test that pins it are a click apart. The helpers every file uses are here,
//! with the test that cuts a token stream at every boundary.

use super::parse;
use crate::diagnostic::Diagnostic;
use crate::lexer;
use crate::tree::{File, Fn, Item};

fn parsed(source: &str) -> (File, Vec<Diagnostic>) {
    let (tokens, lexical) = lexer::lex("a.warp", source);
    assert!(lexical.is_empty(), "{lexical:?}");
    parse("a.warp", source, &tokens)
}

fn clean(source: &str) -> File {
    let (file, diagnostics) = parsed(source);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    file
}

fn codes(source: &str) -> Vec<&'static str> {
    parsed(source)
        .1
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

fn function(source: &str) -> Fn {
    match clean(source).items.remove(0) {
        Item::Fn(function) => function,
        other => panic!("expected a function, got {other:?}"),
    }
}

#[test]
fn truncating_at_every_token_boundary_never_panics() {
    let sources = [
        "module a::b\n\nfn f<'a, T>(x: &'a List<T>) -> Int effect {io} requires x.len > 0 {\n    let y = try std::read(&x[0])\n    if y != 0 {\n        return -y as Int\n    }\n    match y {\n        0 => 1\n        _ => 2\n    }\n}\n\nexample \"works\" {\n    std::assert(f(&l) == 1)\n}\n",
        "module a\n\ntype Shape {\n    Dot {\n        at: Point\n    }\n}\n\nerror E {\n    got: U32\n}\n\nconst c: Int = 0x1F\n\nskill s for [c] {\n    \"Prose.\"\n}\n",
    ];

    for source in sources {
        let (tokens, _) = lexer::lex("a.warp", source);
        for length in 0..=tokens.len() {
            let _ = parse("a.warp", source, &tokens[..length]);
        }
    }
}

mod expressions;
mod items;
mod patterns;
mod remarks;
mod statements;
mod types;
