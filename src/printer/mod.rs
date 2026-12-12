//! The printer: a tree into the one text the canonical form allows ([grammar.md] §8).
//!
//! The printer is total — every tree prints — and it is a function of the tree
//! alone: the tree holds no spans and no formatting, so nothing here can depend
//! on what the source looked like. Every choice §8 would otherwise leave open is
//! a rule instead, which is what makes `parse(print(t)) == t` checkable rather
//! than aspirational.
//!
//! What the printer keeps back is where each node sits in the text it wrote.
//! `print` and `item_text` return the text alone; `item_with_spans` and
//! `print_with_spans` return the text with a range per node, named by a path of
//! §7's field names and list positions ([spans]). That is what an item
//! diagnostic's span is: byte offsets into the item's printed form, recomputed
//! from the tree rather than remembered from source ([contract §6]).
//!
//! One file per region of §7, mirroring the parser and the decoder: [items] is
//! §2, [types] §3, [statements] §4, [expressions] §5 with the [strings] it
//! carries, [patterns] §6, and the [literals] the expressions and patterns
//! print. What every region shares is here: a whole file and an item's text, the
//! indentation every line is written at, the [remarks] §8 rule 6 puts at the end
//! of a line, and the [spans] the text keeps.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [items]: items
//! [types]: types
//! [statements]: statements
//! [expressions]: expressions
//! [strings]: strings
//! [patterns]: patterns
//! [literals]: literals
//! [remarks]: remarks
//! [spans]: spans

use crate::tree::{File, Item};

mod expressions;
mod items;
mod literals;
mod patterns;
mod remarks;
mod spans;
mod statements;
mod strings;
mod types;

pub use spans::{NodePath, Printed, Step};

/// Prints a whole file, ending with a newline.
pub fn print(file: &File) -> String {
    print_with_spans(file).into_text()
}

/// Prints a whole file, with the byte range every node occupies in the text it
/// returns.
///
/// The empty path is the whole file; an item is at `items[i]`, and everything
/// inside it is named below that, as `items[i].body.statements[0].value`.
pub fn print_with_spans(file: &File) -> Printed {
    let mut out = Printed::new();
    out.write("module ");
    out.write(&file.module.join("::"));
    out.write("\n");

    for (at, item) in file.items.iter().enumerate() {
        out.write("\n");
        out.at(
            &[Step::field("items"), Step::index(at)],
            item_with_spans(item),
        );
    }

    out.mark()
}

/// Prints one item, and the examples bound to it, with no trailing blank line.
pub fn item_text(out: &mut String, item: &Item) {
    out.push_str(item_with_spans(item).text());
}

/// Prints one item and the examples bound to it, with the byte range every node
/// occupies in the text it returns.
///
/// The text is exactly what `print` puts in the file for this item, and the
/// ranges are relative to it, which is the printed form a diagnostic's item span
/// counts into ([contract §6]).
///
/// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
pub fn item_with_spans(item: &Item) -> Printed {
    let mut out = Printed::new();
    items::item(&mut out, item);
    out.mark()
}

pub(super) fn indent(level: usize) -> String {
    "    ".repeat(level)
}

#[cfg(test)]
mod tests;
