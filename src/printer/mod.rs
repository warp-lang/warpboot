//! The printer: a tree into the one text the canonical form allows ([grammar.md] §8).
//!
//! The printer is total — every tree prints — and it is a function of the tree
//! alone: the tree holds no spans and no formatting, so nothing here can depend
//! on what the source looked like. Every choice §8 would otherwise leave open is
//! a rule instead, which is what makes `parse(print(t)) == t` checkable rather
//! than aspirational.
//!
//! One file per region of §7, mirroring the parser and the decoder: [items] is
//! §2, [types] §3, [statements] §4, [expressions] §5 with the [strings] it
//! carries, [patterns] §6, and the [literals] the expressions and patterns
//! print. What every region shares is here: a whole file and an item's text, the
//! indentation every line is written at, and the [remarks] §8 rule 6 puts at the
//! end of a line.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [items]: items
//! [types]: types
//! [statements]: statements
//! [expressions]: expressions
//! [strings]: strings
//! [patterns]: patterns
//! [literals]: literals
//! [remarks]: remarks

use crate::tree::File;

mod expressions;
mod items;
mod literals;
mod patterns;
mod remarks;
mod statements;
mod strings;
mod types;

pub use items::item_text;

/// Prints a whole file, ending with a newline.
pub fn print(file: &File) -> String {
    let mut out = String::new();
    out.push_str("module ");
    out.push_str(&file.module.join("::"));
    out.push('\n');

    for item in &file.items {
        out.push('\n');
        item_text(&mut out, item);
    }

    out
}

pub(super) fn indent(level: usize) -> String {
    "    ".repeat(level)
}

#[cfg(test)]
mod tests {
    use super::patterns::pattern_text;
    use super::*;
    use crate::lexer;
    use crate::parser;
    use crate::tree::{Block, Effect, Expr, File, Fn, Item, Lit, Param, Pattern, Prim, Ty};

    fn printed(source: &str) -> String {
        let (tokens, lexical) = lexer::lex("a.warp", source);
        assert!(lexical.is_empty(), "{lexical:?}");
        let (tree, diagnostics) = parser::parse("a.warp", source, &tokens);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        print(&tree)
    }

    /// Parses `source`, prints it, and reads the printed text back.
    fn round_trip(source: &str) -> (String, String) {
        let text = printed(source);
        let (tokens, _) = lexer::lex("a.warp", &text);
        let (tree, diagnostics) = parser::parse("a.warp", &text, &tokens);
        assert!(
            diagnostics.is_empty(),
            "printed text has diagnostics: {diagnostics:?}\n{text}"
        );
        (text.clone(), print(&tree))
    }

    #[test]
    fn an_item_is_a_block_of_text_with_one_blank_line_between_items() {
        let text =
            printed("module a\n\nfn f() -> Unit {\n    ()\n}\n\nfn g() -> Unit {\n    ()\n}\n");

        assert_eq!(
            text,
            "module a\n\nfn f() -> Unit {\n    ()\n}\n\nfn g() -> Unit {\n    ()\n}\n"
        );
    }

    #[test]
    fn a_wrapped_line_is_never_printed() {
        let text = printed(
            "module a\n\nfn f(a: Int, b: Int, c: Int, d: Int, e: Int, g: Int) -> Int {\n    a + b + c + d + e + g\n}\n",
        );

        assert!(text.contains("\n    a + b + c + d + e + g\n"), "{text}");
    }

    #[test]
    fn operators_have_one_space_and_unary_operators_none() {
        let text = printed(
            "module a

fn f(x: Int) -> Int {
    -x+!x
}
",
        );

        assert!(
            text.contains(
                "    -x + !x
"
            ),
            "{text}"
        );
    }

    #[test]
    fn numbers_print_in_decimal_whatever_base_they_were_written_in() {
        let text = printed(
            "module a\n\nconst a: U32 = 0x5741\nconst b: U32 = 0o17\nconst c: U32 = 0b1010\nconst d: U32 = 1_000\n",
        );

        assert!(text.contains("const a: U32 = 22337"), "{text}");
        assert!(text.contains("const b: U32 = 15"), "{text}");
        assert!(text.contains("const c: U32 = 10"), "{text}");
        assert!(text.contains("const d: U32 = 1000"), "{text}");
    }

    #[test]
    fn a_float_reads_back_as_the_same_value() {
        let (text, again) = round_trip("module a\n\nconst x: F64 = 1.5e3\n");

        assert!(text.contains("const x: F64 = 1500.0"), "{text}");
        assert_eq!(text, again);
    }

    #[test]
    fn else_follows_the_closing_brace_of_its_if() {
        let text = printed(
            "module a\n\nfn f(x: Int) -> Int {\n    if x > 0 {\n        1\n    } else if x < 0 {\n        2\n    } else {\n        3\n    }\n}\n",
        );

        assert!(text.contains("    } else if x < 0 {\n"), "{text}");
        assert!(text.contains("    } else {\n"), "{text}");
        assert!(!text.contains("}\n    else"), "{text}");
    }

    #[test]
    fn a_string_prints_with_the_smallest_escape_set() {
        let text = printed("module a\n\nfn f() -> String {\n    \"a\\tb\\u{1}{{literal}}\"\n}\n");

        assert!(text.contains("\"a\\tb\\u{1}{{literal}}\""), "{text}");
    }

    #[test]
    fn an_interpolation_prints_its_expression() {
        let text = printed("module a\n\nfn f(name: &String) -> String {\n    \"hi {name}\"\n}\n");

        assert!(text.contains("\"hi {name}\""), "{text}");
    }

    #[test]
    fn try_and_a_cast_each_take_one_space() {
        let text = printed("module a\n\nfn f(x: Int) -> Int {\n    try g(x) as Int\n}\n");

        assert!(text.contains("    try g(x) as Int\n"), "{text}");
    }

    #[test]
    fn doc_text_prints_above_the_item() {
        let text = printed("module a\n\n// One.\n// Two.\nfn f() -> Unit {\n    ()\n}\n");

        assert!(
            text.contains("// One.\n// Two.\nfn f() -> Unit {"),
            "{text}"
        );
    }

    #[test]
    fn a_tree_a_client_constructed_prints_too() {
        let tree = File {
            module: vec!["a".to_owned()],
            items: vec![Item::Fn(Fn {
                public: true,
                name: "f".to_owned(),
                type_params: Vec::new(),
                params: vec![Param {
                    name: "x".to_owned(),
                    ty: Ty::Prim(Prim::Int),
                }],
                returns: Ty::Union(vec![
                    Ty::Prim(Prim::Int),
                    Ty::Named {
                        path: vec!["Bad".to_owned()],
                        args: Vec::new(),
                    },
                ]),
                effects: vec![Effect::Io],
                requires: None,
                ensures: None,
                body: Block {
                    statements: Vec::new(),
                    value: Some(Box::new(Expr::Name("x".to_owned()))),
                    value_remark: None,
                    remark: None,
                },
                examples: Vec::new(),
                doc: vec!["A tree from a patch.".to_owned()],
                remark: None,
            })],
        };

        assert_eq!(
            print(&tree),
            "module a\n\n// A tree from a patch.\npub fn f(x: Int) -> Int | Bad effect {io} {\n    x\n}\n"
        );
    }

    #[test]
    fn precedence_is_restored_by_parentheses_where_it_matters() {
        let text = printed(
            "module a\n\nfn f(a: Bool, b: Bool, c: Bool) -> Bool {\n    (a || b) && c\n}\n",
        );

        assert!(text.contains("    (a || b) && c\n"), "{text}");
    }

    #[test]
    fn a_pattern_literal_and_a_binding_print_as_written() {
        let text = printed(
            "module a\n\nfn f(p: (Int, Int)) -> Int {\n    match p {\n        (0, x) => x\n        (1, _) => 2\n    }\n}\n",
        );

        assert!(text.contains("        (0, x) => x\n"), "{text}");
        assert!(text.contains("        (1, _) => 2\n"), "{text}");
    }

    #[test]
    fn a_remark_prints_at_the_end_of_the_line_it_belongs_to() {
        let text = printed(
            "module a\n\nfn f() -> Int {\n    let x = 1 // the binding\n    x // the value\n}\n",
        );

        assert!(text.contains("    let x = 1 // the binding\n"), "{text}");
        assert!(text.contains("    x // the value\n"), "{text}");
    }

    #[test]
    fn two_programs_that_differ_only_in_where_a_remark_sits_print_differently() {
        let first = printed(
            "module a\n\nfn f() -> Int {\n    let x = 1 // note\n    let y = 2\n    x\n}\n",
        );
        let second = printed(
            "module a\n\nfn f() -> Int {\n    let x = 1\n    let y = 2 // note\n    x\n}\n",
        );

        assert_ne!(first, second);
    }

    #[test]
    fn printing_is_idempotent_and_the_tree_survives_it() {
        let (text, again) = round_trip(
            "module a::b\n\n// Docs.\ntype Shape {\n    Dot {\n        at: Point\n    }\n}\n\nerror Bad {\n    got: U32\n}\n\nconst n: U32 = 0x10\n\nprimitive fn read(path: &String) -> Bytes | Bad effect {io}\n\nfn f<'a, T>(values: &'a List<T>, out: &mut List<U8>) -> Int effect {io} requires values.len > 0 {\n    let mut total = 0\n    for value in values {\n        total = total + 1\n    }\n    match total {\n        0 => 0\n        _ => 1\n    }\n}\n\nexample \"works\" {\n    std::assert(f(&l, &o) == 0)\n}\n\ninstruction be_careful for [f] {\n    \"Check the length first.\"\n}\n",
        );

        assert_eq!(text, again);
    }

    #[test]
    fn a_pattern_names_a_case_by_the_path_that_declares_it() {
        let source = "module a\n\nfn f() -> Int {\n    match p {\n        std::IoError => 0\n        a::b::Missing => 1\n    }\n}\n";
        let text = printed(source);

        assert!(text.contains("        std::IoError => 0\n"), "{text}");
        assert!(text.contains("        a::b::Missing => 1\n"), "{text}");
        assert_eq!(text, printed(&text), "a path prints as written, once");
    }

    #[test]
    fn a_literal_pattern_prints_the_value_it_matches() {
        let pattern = Pattern::Lit(Lit::Int(7));
        assert_eq!(pattern_text(&pattern), "7");
        assert_eq!(pattern_text(&Pattern::Lit(Lit::Bool(true))), "true");
        assert_eq!(pattern_text(&Pattern::Wild), "_");
    }
}
