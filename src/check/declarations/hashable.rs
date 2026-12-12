//! `WARP-E0302 unhashable-key`: what §6 classifies, and the third answer it
//! needs ([types.md] §6, [decision 0021]).
//!
//! §6 states two positive classes — every primitive is hashable, a declared type
//! is hashable when all of its fields are — and decision 0021 states one negative:
//! a type parameter is not. Everything else the type system has is unclassified
//! by both, so this answers three ways rather than two and reports only what it
//! knows. `Unknown` is not an acceptance: it is the absence of a statement, and it
//! is what a tuple, a reference, a union, a collection, the unit type, and a
//! declared type with such a field all answer until [warp#217] says otherwise.
//!
//! A function type is the one form outside those three sentences, and decision
//! 0021 is why it is not `Unknown`: it names `Map<Holder, V>`, beside
//! `type Holder { cb: fn(Int) -> Int }`, as `E0302` itself, which is a statement
//! that a function value has no structural hash. [warp#217] asks for the sentence
//! in §6 that would say so; the decision already asserts the answer this reads.
//!
//! Hashability is a property of the *declaration*, not of an instantiation:
//! [decision 0021]'s "instantiation is uniform" means `Bag<T>` cannot be hashable
//! for the arguments some program writes and unhashable for the rest, so a field
//! whose type is a parameter makes the whole type unhashable. That is also why a
//! cycle answers `Unknown`: the recursion is already `E0301`'s report, and a
//! second diagnosis about a hash that cannot exist would be a second message for
//! one mistake.
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [decision 0021]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0021-a-map-key-is-not-a-type-parameter.md
//! [warp#217]: https://github.com/warp-lang/warp/issues/217

use std::collections::BTreeSet;

use crate::tree::Ty;

use super::{Declared, is_collection, is_param, resolve};

/// Whether §6 classifies a type as hashable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hash {
    /// §6 classifies it, and it is hashable.
    Yes,
    /// §6 or decision 0021 classifies it, and it is not.
    No,
    /// Neither sentence classifies it, so nothing is reported.
    Unknown,
}

/// What §6 says about `ty`, which the item writing it declares `params` in.
pub(super) fn of(ty: &Ty, module: &str, params: &[&str], declared: &[Declared<'_>]) -> Hash {
    hash(ty, module, params, declared, &mut BTreeSet::new())
}

fn hash(
    ty: &Ty,
    module: &str,
    params: &[&str],
    declared: &[Declared<'_>],
    visiting: &mut BTreeSet<usize>,
) -> Hash {
    match ty {
        Ty::Prim(_) => Hash::Yes,
        Ty::Named { path, .. } => {
            if is_param(path, params) {
                return Hash::No;
            }
            if is_collection(path) {
                return Hash::Unknown;
            }
            match resolve(module, path, declared) {
                Some(index) => declared_hash(index, declared, visiting),
                None => Hash::Unknown,
            }
        }
        Ty::Fn { .. } => Hash::No,
        Ty::Ref { .. } | Ty::RefMut { .. } | Ty::Tuple(_) | Ty::Union(_) | Ty::Unit => {
            Hash::Unknown
        }
    }
}

/// Whether a declared type is hashable: every field is, and a cycle in the
/// fields is not a hash at all.
fn declared_hash(index: usize, declared: &[Declared<'_>], visiting: &mut BTreeSet<usize>) -> Hash {
    if !visiting.insert(index) {
        return Hash::Unknown;
    }

    let candidate = &declared[index];
    let mut answer = Hash::Yes;
    for field in &candidate.fields {
        match hash(
            field.ty,
            candidate.module,
            &candidate.params,
            declared,
            visiting,
        ) {
            Hash::No => {
                answer = Hash::No;
                break;
            }
            Hash::Unknown => answer = Hash::Unknown,
            Hash::Yes => {}
        }
    }

    visiting.remove(&index);
    answer
}
