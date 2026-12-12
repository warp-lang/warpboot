//! §9's table row by row, and the facts the model fixes that no rendering shows.
//!
//! The rendering is part of the contract, so every row is asserted as an exact
//! string rather than a shape: a space in the wrong place is a parity failure.

use crate::tree::Prim;

use super::Type;

/// A module path from `a::b`, as the tree holds one.
fn module(path: &str) -> Vec<String> {
    path.split("::").map(str::to_owned).collect()
}

/// A declared type in `module_path`, with no arguments.
fn declared(module_path: &str, name: &str) -> Type {
    instantiated(module_path, name, Vec::new())
}

/// A declared type in `module_path`, with its arguments.
fn instantiated(module_path: &str, name: &str, args: Vec<Type>) -> Type {
    Type::Named {
        module: module(module_path),
        name: name.to_owned(),
        args,
    }
}

/// `U32`.
fn u32_ty() -> Type {
    Type::Prim(Prim::U32)
}

/// `Bool`.
fn bool_ty() -> Type {
    Type::Prim(Prim::Bool)
}

/// `&T`.
fn shared(ty: Type) -> Type {
    Type::Ref {
        lifetime: None,
        ty: Box::new(ty),
    }
}

/// A union of `Header` and `BadMagic`, both `header`'s.
fn fallible() -> Type {
    Type::Union(vec![
        declared("header", "Header"),
        declared("header", "BadMagic"),
    ])
}

/// `fn(Int) -> Bool`, for the positions a `fn` type must be parenthesized in.
fn predicate() -> Type {
    Type::Fn {
        params: vec![Type::Prim(Prim::Int)],
        returns: Box::new(bool_ty()),
    }
}

#[test]
fn a_primitive_and_a_declared_type_render_their_names() {
    let from = module("header");

    assert_eq!(u32_ty().render(&from), "U32");
    assert_eq!(Type::Prim(Prim::String).render(&from), "String");
    assert_eq!(declared("header", "Header").render(&from), "Header");
}

#[test]
fn a_name_not_unique_from_the_reporting_item_keeps_its_module_path() {
    let from = module("parser");

    assert_eq!(declared("header", "Header").render(&from), "header::Header");
    assert_eq!(
        declared("lexer::scan", "Token").render(&from),
        "lexer::scan::Token"
    );
}

#[test]
fn a_reference_renders_without_its_lifetime() {
    let from = module("lexer");

    assert_eq!(shared(Type::Prim(Prim::Bytes)).render(&from), "&Bytes");
    assert_eq!(
        Type::RefMut {
            lifetime: Some("'a".to_owned()),
            ty: Box::new(Type::List(Box::new(declared("lexer", "Token")))),
        }
        .render(&from),
        "&mut List<Token>"
    );
}

#[test]
fn a_tuple_renders_its_members_and_a_one_member_tuple_keeps_its_comma() {
    let from = module("lexer");

    assert_eq!(
        Type::Tuple(vec![u32_ty(), declared("lexer", "Span")]).render(&from),
        "(U32, Span)"
    );
    assert_eq!(Type::Tuple(vec![u32_ty()]).render(&from), "(U32,)");
    assert_eq!(Type::unit().render(&from), "()");
}

#[test]
fn a_function_value_renders_its_parameters_and_return() {
    let from = module("header");

    assert_eq!(
        Type::Fn {
            params: vec![shared(Type::Prim(Prim::Bytes))],
            returns: Box::new(declared("header", "Header")),
        }
        .render(&from),
        "fn(&Bytes) -> Header"
    );
}

#[test]
fn a_union_renders_its_arms() {
    assert_eq!(fallible().render(&module("header")), "Header | BadMagic");
}

#[test]
fn a_generic_instantiation_renders_one_space_after_the_comma() {
    let from = module("parser");

    assert_eq!(
        Type::List(Box::new(declared("lexer", "Token"))).render(&module("lexer")),
        "List<Token>"
    );
    assert_eq!(
        Type::Map(Box::new(Type::Prim(Prim::String)), Box::new(u32_ty())).render(&from),
        "Map<String, U32>"
    );
    assert_eq!(
        instantiated("parser", "Pair", vec![u32_ty()]).render(&from),
        "Pair<U32>"
    );
    assert_eq!(
        Type::Map(
            Box::new(declared("header", "Header")),
            Box::new(declared("lexer", "Token"))
        )
        .render(&from),
        "Map<header::Header, lexer::Token>"
    );
}

#[test]
fn a_type_parameter_renders_its_name() {
    let from = module("parser");

    assert_eq!(Type::Param("T".to_owned()).render(&from), "T");
    assert_eq!(
        Type::List(Box::new(Type::Param("T".to_owned()))).render(&from),
        "List<T>"
    );
}

#[test]
fn identical_fields_and_different_names_are_not_equal() {
    assert_eq!(declared("header", "Header"), declared("header", "Header"));
    assert_ne!(declared("header", "Header"), declared("other", "Header"));
    assert_ne!(declared("header", "Header"), declared("header", "Trailer"));
    assert_eq!(
        Type::List(Box::new(declared("lexer", "Token"))),
        Type::List(Box::new(declared("lexer", "Token")))
    );
    assert_ne!(
        Type::List(Box::new(declared("lexer", "Token"))),
        Type::List(Box::new(declared("header", "Header")))
    );
}

#[test]
fn a_lifetime_is_not_part_of_a_type() {
    let explicit = Type::Ref {
        lifetime: Some("'a".to_owned()),
        ty: Box::new(Type::Prim(Prim::Bytes)),
    };

    assert_eq!(explicit, shared(Type::Prim(Prim::Bytes)));
    assert_eq!(
        explicit.render(&module("parser")),
        shared(Type::Prim(Prim::Bytes)).render(&module("parser"))
    );
    assert_ne!(
        shared(Type::Prim(Prim::Bytes)),
        Type::RefMut {
            lifetime: None,
            ty: Box::new(Type::Prim(Prim::Bytes)),
        }
    );
}

#[test]
fn the_unit_type_is_not_a_primitive_name() {
    assert_eq!(Prim::named("Unit"), None);
    assert!(Type::unit().is_unit());
    assert!(!bool_ty().is_unit());
    assert_eq!(Type::unit().render(&module("parser")), "()");
}

#[test]
fn a_function_or_union_where_a_neighbour_would_eat_it_is_parenthesized() {
    let from = module("header");

    assert_eq!(
        Type::Tuple(vec![predicate(), fallible()]).render(&from),
        "((fn(Int) -> Bool), (Header | BadMagic))"
    );
    assert_eq!(
        Type::List(Box::new(fallible())).render(&from),
        "List<(Header | BadMagic)>"
    );
    assert_eq!(shared(fallible()).render(&from), "&(Header | BadMagic)");
    assert_eq!(
        Type::Union(vec![predicate(), declared("header", "BadMagic")]).render(&from),
        "(fn(Int) -> Bool) | BadMagic"
    );
}

#[test]
fn nothing_inserts_a_space_of_its_own() {
    let from = module("parser");
    let nested = Type::Map(
        Box::new(Type::Prim(Prim::String)),
        Box::new(Type::List(Box::new(Type::RefMut {
            lifetime: None,
            ty: Box::new(declared("header", "Header")),
        }))),
    );

    assert_eq!(
        nested.render(&from),
        "Map<String, List<&mut header::Header>>"
    );
    for value in [
        nested,
        fallible(),
        predicate(),
        Type::Tuple(vec![predicate(), fallible()]),
        Type::unit(),
    ] {
        let text = value.render(&from);
        assert!(!text.contains("  "), "{text:?} has two spaces");
        assert_eq!(
            text.trim(),
            text,
            "{text:?} has a leading or trailing space"
        );
    }
}

#[test]
fn copyable_is_the_copy_column_of_the_table() {
    let bytes = Type::Prim(Prim::Bytes);
    let exclusive = Type::RefMut {
        lifetime: None,
        ty: Box::new(u32_ty()),
    };

    assert!(bool_ty().is_copyable());
    assert!(u32_ty().is_copyable());
    assert!(Type::Prim(Prim::F64).is_copyable());
    assert!(!Type::Prim(Prim::String).is_copyable());
    assert!(!bytes.is_copyable());
    assert!(Type::unit().is_copyable());
    assert!(Type::Tuple(vec![u32_ty(), bool_ty()]).is_copyable());
    assert!(!Type::Tuple(vec![u32_ty(), Type::Prim(Prim::String)]).is_copyable());
    assert!(!declared("header", "Header").is_copyable());
    assert!(!Type::List(Box::new(u32_ty())).is_copyable());
    assert!(!Type::Map(Box::new(u32_ty()), Box::new(u32_ty())).is_copyable());
    assert!(!predicate().is_copyable());
    assert!(!fallible().is_copyable());
    assert!(Type::Union(vec![u32_ty(), bool_ty()]).is_copyable());
    assert!(shared(u32_ty()).is_copyable());
    assert!(exclusive.is_copyable());
    assert!(!Type::Param("T".to_owned()).is_copyable());
}

#[test]
fn a_reference_yields_its_referent() {
    let list = Type::List(Box::new(declared("lexer", "Token")));

    assert_eq!(
        shared(Type::Prim(Prim::Bytes)).referent(),
        Some(&Type::Prim(Prim::Bytes))
    );
    assert_eq!(
        Type::RefMut {
            lifetime: None,
            ty: Box::new(list.clone()),
        }
        .referent(),
        Some(&list)
    );
    assert_eq!(u32_ty().referent(), None);
    assert_eq!(Type::unit().referent(), None);
}

#[test]
fn a_map_may_hold_a_parameter_and_a_check_refuses_it_as_a_key() {
    let map = Type::Map(
        Box::new(Type::Param("K".to_owned())),
        Box::new(Type::Param("V".to_owned())),
    );

    assert_eq!(map.render(&module("cache")), "Map<K, V>");
    assert!(
        match &map {
            Type::Map(key, _) => key.is_type_parameter(),
            _ => false,
        },
        "a Map's key is the model's Type, and a parameter is one"
    );
    assert!(!declared("cache", "Cache").is_type_parameter());
}
