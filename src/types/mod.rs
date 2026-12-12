//! The checker's types, and the equality it compares them with ([types.md]
//! §2–§8).
//!
//! [`Ty`](crate::tree::Ty) is a type as it is written; this is a type as the
//! checker holds it. The difference is what §4 calls nominal identity: a written
//! `Header` is a path, name resolution turns it into a module path and a name,
//! and two types with the same fields and different names are two types. It is
//! also where the specification's erasures happen — a lifetime is a property of
//! a signature, not of the type it types (§9, [model.md] §4) — so [`Type`]
//! carries a reference's lifetime for the checks that elide and enforce
//! lifetimes, and neither equality nor §9's rendering reads it.
//!
//! What the model fixes, by section:
//!
//! - §2's primitives are [`Prim`], and the unit type is `()`: it is the empty
//!   tuple of §3, not a primitive name ([warp#208]), so [`Type::Unit`] renders
//!   `()` and [`Prim::named`] answers `None` for `Unit`.
//! - §2's copy/move table is [`Type::is_copyable`]: the four primitives whose
//!   column says they copy, a reference, and a tuple or a union when every member
//!   or case copies; everything else — `String`, `Bytes`, a declared type, a
//!   collection, a function value, a type parameter — moves. A reference copies
//!   because it owns nothing and a copy is another handle to the same borrow, not
//!   a second borrow, and a union copies with the case it holds ([decision 0022]).
//!   A parameter moves because copying is not one of §5's operations, and a value
//!   read out of a live borrow therefore cannot be copied out ([decision 0019]).
//! - §3's reference is [`Type::Ref`] or [`Type::RefMut`]. [`Type::referent`] is
//!   the type `*r` denotes and an access through `r` reads: the referent, not a
//!   copy of it, so reading it copies or moves by [`Type::is_copyable`]
//!   ([decision 0015], [decision 0018]).
//! - §4's declared type is [`Type::Named`], whose identity is its module path and
//!   its name. Recursion needs no indirection here: `type Node { next: Node }`
//!   is a name that denotes the same nominal type, and §4's refusal of it is a
//!   check rather than a shape.
//! - §5's parameter is [`Type::Param`]: a name and nothing else. There are no
//!   bounds, so there is no bound to carry.
//! - §6's collections are [`Type::List`] and [`Type::Map`], part of the language
//!   rather than a nominal type some module declares. A `Map`'s key is a
//!   [`Type`] like any other, and a type parameter never keys one — hashing is
//!   not on §5's list ([decision 0021]);
//!   [`Type::is_type_parameter`] is the fact that rule reads.
//! - §9's rendering is [`Type::render`], the one string form.
//!
//! Not here: a `Ty -> Type` lowering, because a declared type's module path is
//! what name resolution produces (warpboot#70), and the place, field, index,
//! `.len` and call machinery (warpboot#79, warpboot#83). The model's part in
//! those is the referent and the copy/move split; the rules that use them are
//! the checks'. Hashability is a check's question too: §6 leaves a tuple, a
//! collection, a reference and a function type unclassified (warp#217), so this
//! module states only that a parameter is one, and the check that holds a
//! declaration's fields (warpboot#82) applies the rest.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
//! [warp#208]: https://github.com/warp-lang/warp/issues/208
//! [warp#217]: https://github.com/warp-lang/warp/issues/217
//! [decision 0015]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0015-an-access-reads-through-a-reference.md
//! [decision 0018]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0018-a-dereference-denotes-the-referent.md
//! [decision 0019]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0019-nothing-copies-a-value-out-of-a-borrow.md
//! [decision 0021]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0021-a-map-key-is-not-a-type-parameter.md
//! [decision 0022]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0022-a-reference-is-copyable-and-a-union-copies-with-its-cases.md

use crate::tree::Prim;

mod render;

#[cfg(test)]
mod tests;

/// A type, as the checker holds it ([types.md] §2–§8).
///
/// Every form a written type has is here, and nothing else is: an effect is a
/// clause on a signature rather than a type ([model.md] §9), and a lifetime is
/// carried by a reference and by no other node, because §9 erases it from the
/// rendering and [model.md] §4 erases it at run time.
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
/// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
#[derive(Debug, Clone)]
pub enum Type {
    /// A primitive (§2): `Bool`, `Int`, `U32`, `F64`, `String`, or `Bytes`.
    Prim(Prim),
    /// A type parameter (§5), written `T` and naming nothing declared.
    Param(String),
    /// A declared type (§4), nominal in its module path and its name.
    Named {
        /// The module path that declares it, segment by segment; never empty.
        module: Vec<String>,
        /// The name the `type` or `error` item declares.
        name: String,
        /// The type arguments of an instantiation (§5), in order; empty when
        /// none are written. A lifetime argument is erased with the lifetime.
        args: Vec<Type>,
    },
    /// A shared reference (§3), `&T` or `&'a T`.
    Ref {
        /// The lifetime, when the source writes one; erased from equality and
        /// from the rendering.
        lifetime: Option<String>,
        /// The referent.
        ty: Box<Type>,
    },
    /// An exclusive reference (§3), `&mut T` or `&'a mut T`.
    RefMut {
        /// The lifetime, when the source writes one.
        lifetime: Option<String>,
        /// The referent.
        ty: Box<Type>,
    },
    /// A tuple of one or more members (§3). The empty tuple is [`Type::Unit`],
    /// not a `Tuple` with no members: §2 says `()` is the unit type, and §3's
    /// grammar cannot write a tuple of none.
    Tuple(Vec<Type>),
    /// The unit type (§2): the empty tuple, written `()`.
    Unit,
    /// A function value (§3), `fn(A, B) -> R`, describing both a function and a
    /// closure.
    Fn {
        /// The parameter types, in order.
        params: Vec<Type>,
        /// The return type, which carries the union of a fallible function.
        returns: Box<Type>,
    },
    /// A union (§3), `T | E | F` ([decision 0002]). At least one arm: §3 cannot
    /// write a union with none.
    ///
    /// [decision 0002]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0002-error-cases-in-the-return-type.md
    Union(Vec<Type>),
    /// A `List<T>` (§6), part of the language rather than a declared type.
    List(Box<Type>),
    /// A `Map<K, V>` (§6), part of the language rather than a declared type.
    Map(Box<Type>, Box<Type>),
}

impl Type {
    /// The unit type, `()` (§2).
    pub fn unit() -> Self {
        Type::Unit
    }

    /// Whether this is the unit type.
    pub fn is_unit(&self) -> bool {
        matches!(self, Type::Unit)
    }

    /// Whether this is a type parameter (§5).
    ///
    /// The one fact [decision 0021]'s key rule needs from the model: a parameter
    /// has no fields and no bound, so it is not hashable and cannot key a `Map`.
    ///
    /// [decision 0021]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0021-a-map-key-is-not-a-type-parameter.md
    pub fn is_type_parameter(&self) -> bool {
        matches!(self, Type::Param(_))
    }

    /// The referent of a reference, `Some` on a `&T` and a `&mut T` (§3).
    ///
    /// This is what `*r` denotes ([decision 0018]) and what an access through
    /// `r` reads ([decision 0015]): the referent itself, not a copy of it.
    ///
    /// [decision 0015]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0015-an-access-reads-through-a-reference.md
    /// [decision 0018]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0018-a-dereference-denotes-the-referent.md
    pub fn referent(&self) -> Option<&Type> {
        match self {
            Type::Ref { ty, .. } | Type::RefMut { ty, .. } => Some(ty),
            _ => None,
        }
    }

    /// Whether a value of this type is copied rather than moved ([model.md] §2).
    ///
    /// §2's copyable column is `Bool`, `Int`, `U32`, `F64`, a reference, a tuple
    /// of copyable values, and a union whose every case is copyable; everything
    /// else moves. A reference copies because it names a place and owns nothing —
    /// it is never dropped (§5), so a copy duplicates no storage — and a copy is
    /// another handle to the same borrow rather than a second borrow
    /// ([decision 0022]). A union copies with the case it holds, so it copies
    /// when every case does, which is §3's tuple rule over arms. A parameter is in
    /// everything else: copying is not one of §5's operations, so nothing
    /// establishes that an instantiation is copyable, which is why a value cannot
    /// be copied out of a live borrow ([decision 0019]).
    ///
    /// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
    /// [decision 0019]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0019-nothing-copies-a-value-out-of-a-borrow.md
    /// [decision 0022]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0022-a-reference-is-copyable-and-a-union-copies-with-its-cases.md
    pub fn is_copyable(&self) -> bool {
        match self {
            Type::Prim(prim) => {
                matches!(prim, Prim::Bool | Prim::Int | Prim::U32 | Prim::F64)
            }
            Type::Ref { .. } | Type::RefMut { .. } => true,
            Type::Tuple(items) => items.iter().all(Type::is_copyable),
            Type::Union(arms) => arms.iter().all(Type::is_copyable),
            Type::Unit => true,
            _ => false,
        }
    }
}

/// Two types are equal when they are the same type (§4), which is nominal.
///
/// The comparison is structural over every field except a reference's lifetime:
/// §9 erases a lifetime from the one rendering, [model.md] §4 erases it at run
/// time, and §11 gives the language no subtyping or variance, so a lifetime is a
/// property of the signature a type appears in rather than of the type. `&'a
/// Bytes` and `&Bytes` are therefore one type here, which is also what keeps
/// equality from being finer than the string a diagnostic carries.
///
/// A declared type compares by module path, name, and arguments: two types with
/// identical fields and different names are different types, and a `List<Token>`
/// is not a `List<Header>`.
///
/// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
impl PartialEq for Type {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Type::Prim(left), Type::Prim(right)) => left == right,
            (Type::Param(left), Type::Param(right)) => left == right,
            (
                Type::Named {
                    module: left_module,
                    name: left_name,
                    args: left_args,
                },
                Type::Named {
                    module: right_module,
                    name: right_name,
                    args: right_args,
                },
            ) => left_module == right_module && left_name == right_name && left_args == right_args,
            (Type::Ref { ty: left, .. }, Type::Ref { ty: right, .. }) => left == right,
            (Type::RefMut { ty: left, .. }, Type::RefMut { ty: right, .. }) => left == right,
            (Type::Tuple(left), Type::Tuple(right)) => left == right,
            (Type::Unit, Type::Unit) => true,
            (
                Type::Fn {
                    params: left_params,
                    returns: left_returns,
                },
                Type::Fn {
                    params: right_params,
                    returns: right_returns,
                },
            ) => left_params == right_params && left_returns == right_returns,
            (Type::Union(left), Type::Union(right)) => left == right,
            (Type::List(left), Type::List(right)) => left == right,
            (Type::Map(left_key, left_value), Type::Map(right_key, right_value)) => {
                left_key == right_key && left_value == right_value
            }
            _ => false,
        }
    }
}

impl Eq for Type {}
