//! An integer literal's type, and whether it fits ([types.md] §7, §8).
//!
//! §7 leaves an integer literal untyped until "its context fixes it": `let n:
//! U32 = 1` is a `U32`, `let n = 1` is an `Int` (§8's default), and a literal
//! outside the range of the type it was given is `WARP-E0203
//! literal-out-of-range`. A float literal is always `F64` and is not here: §7
//! gives it one type in every position, so no check has a question to ask.
//!
//! What fixes a literal is a position that writes the type it requires — a `let`
//! annotation, a call's argument through its parameter, a returned value, a
//! tuple's written member, and the referent a written `&T` or `&mut T` gives. A
//! position that writes no type is §8's default, `Int`; a condition writes
//! `Bool`, which no integer literal is, so the literal is `Int` there and
//! `E0101` reports the condition.
//!
//! What does not fix one is an operand of a binary operator: [warp#245] asks
//! whether the other operand is the literal's context — whether `1 + n` with `n:
//! U32` is accepted or is `E0101` — and two readings obey every sentence §7
//! writes. Until that decides, an operand literal is left untyped
//! ([`super::expr::type_of`]) and no range check fires for one: typing it either
//! way would encode one of the two answers, and a wrong `E0101` or `E0203` is
//! worse than the silence the checker already gives.
//!
//! A cast's value is not a position either. §7 says a conversion whose value is
//! out of range aborts at run time — `4294967296 as U32` is a program that
//! compiles and aborts — so no range check is this file's to report there.
//!
//! The catalogue's `E0203` row carries no parameters (`[]` in
//! [diagnostics.json]) and no fix, so the object is a code, a template and a
//! span. Naming the value and the type it was given is a change to that row,
//! filed rather than guessed ([warp#250]).
//!
//! A string literal is not here either: decision 0020 types one `&String` and an
//! interpolated one `String`, and the pin predates it, so `warpboot#139` owns
//! that half.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [diagnostics.json]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.json
//! [warp#245]: https://github.com/warp-lang/warp/issues/245
//! [warp#250]: https://github.com/warp-lang/warp/issues/250

use crate::diagnostic::Diagnostic;
use crate::printer::Step;
use crate::tree::{Expr, Prim};
use crate::types::Type;

use super::Ctx;

/// `WARP-E0203 literal-out-of-range` ([diagnostics.md] §3).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(super) const OUT_OF_RANGE: &str = "WARP-E0203";
/// The template `WARP-E0203` carries.
pub(super) const RANGE_TEMPLATE: &str = "literal-out-of-range";

/// The type `value` takes in a position that requires `expected` (§7, §8).
///
/// `expected` is the type the position writes, or `None` when it writes none and
/// §8's default answers. The answer is `Int` unless the position requires a
/// `U32`: those are the two types §7 gives an integer literal, and `F64` is not
/// one — §7's cast is the only conversion between them, so an integer literal
/// where an `F64` is required is an `Int` and `E0101` reports it.
///
/// `None` returns only when the literal does not fit, so that the caller reports
/// `E0203` and not also a mismatch: one condition, one code.
pub(super) fn integer(
    ctx: &mut Ctx,
    value: &Expr,
    path: &[Step],
    expected: Option<&Type>,
) -> Option<Type> {
    let (negative, magnitude) = written(value)?;
    let ty = Type::Prim(match expected {
        Some(Type::Prim(Prim::U32)) => Prim::U32,
        _ => Prim::Int,
    });

    if fits(negative, magnitude, &ty) {
        return Some(ty);
    }

    out_of_range(ctx, path);
    None
}

/// The value `value` writes: its magnitude, and whether a `-` precedes it.
///
/// The parser reads `-1` as a negation whose operand is the literal `1`
/// ([grammar.md] §5), so the sign is the node above the digits and the two
/// together are one literal: `let n: U32 = -1` is a value that does not fit,
/// not a negation of one that does.
///
/// [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
fn written(value: &Expr) -> Option<(bool, u128)> {
    match value {
        Expr::Int(magnitude) => Some((false, *magnitude)),
        Expr::Neg(inner) => match inner.as_ref() {
            Expr::Int(magnitude) => Some((true, *magnitude)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a literal of this sign and magnitude is in `ty`'s range (§2).
///
/// `Int` is signed 64-bit two's complement, so its negative end reaches one
/// further than its positive one, and `U32` is unsigned 32-bit: no negative
/// value fits it, and `-0` is the one negative spelling that is zero.
fn fits(negative: bool, magnitude: u128, ty: &Type) -> bool {
    match ty {
        Type::Prim(Prim::U32) => magnitude == 0 || (!negative && magnitude <= u128::from(u32::MAX)),
        _ => {
            let limit = 1u128 << 63;
            if negative {
                magnitude <= limit
            } else {
                magnitude < limit
            }
        }
    }
}

/// Reports `WARP-E0203` at the literal `path` names.
///
/// The span is the literal's own — the digits, and the sign when one is written
/// — in the item's printed form, which is where every item diagnostic's offsets
/// point ([contract §6]).
///
/// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
fn out_of_range(ctx: &mut Ctx, path: &[Step]) {
    let Some(range) = ctx.printed.span(path) else {
        return;
    };

    ctx.diagnostics.push(Diagnostic::in_item(
        OUT_OF_RANGE,
        RANGE_TEMPLATE,
        ctx.id,
        range.start,
        range.end,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int() -> Type {
        Type::Prim(Prim::Int)
    }

    fn u32() -> Type {
        Type::Prim(Prim::U32)
    }

    #[test]
    fn an_int_literal_fits_both_ends_of_its_range() {
        assert!(fits(true, 1u128 << 63, &int()), "-9223372036854775808");
        assert!(
            fits(false, (1u128 << 63) - 1, &int()),
            "9223372036854775807"
        );
        assert!(!fits(false, 1u128 << 63, &int()), "one past the top");
        assert!(
            !fits(true, (1u128 << 63) + 1, &int()),
            "one past the bottom"
        );
    }

    #[test]
    fn a_u32_literal_is_never_negative_and_fits_at_its_top() {
        assert!(fits(false, 0, &u32()));
        assert!(fits(false, u128::from(u32::MAX), &u32()));
        assert!(!fits(false, u128::from(u32::MAX) + 1, &u32()));
        assert!(!fits(true, 1, &u32()), "-1");
        assert!(fits(true, 0, &u32()), "-0 is zero");
    }
}
