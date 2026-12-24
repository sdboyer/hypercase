// Ported from github.com/sdboyer/hypercase/regfile_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::fmt::Debug;

use super::{own_name, unqualified};
use crate::archive::View;
use crate::suite::Ty;

// Types of the crate, which std::any::type_name qualifies by their
// module's path.
struct NameRow;
struct NameBox<T>(T);

// A module whose name has a character that is neither a letter nor a
// digit: its second, a combining mark.
mod क्ष {
    pub struct Row;
}

/// The own name of `T`.
fn own<T: 'static>() -> String {
    own_name(Ty::of::<T>().name)
}

/// A registry names a Rust type by its own name: through any reference or
/// raw pointer, its name as written, without the path that qualifies it,
/// in a generic type's arguments too. A type with no name of its own is
/// Rust's spelling of it, with each type in it unqualified. Go:
/// TestOwnName.
#[test]
fn test_own_name() {
    let cases: Vec<(String, &str)> = vec![
        (own::<NameRow>(), "NameRow"),
        (own::<&'static NameRow>(), "NameRow"),
        (own::<&'static mut NameRow>(), "NameRow"),
        (own::<&'static &'static NameRow>(), "NameRow"),
        (own::<*const NameRow>(), "NameRow"),
        (own::<*mut NameRow>(), "NameRow"),
        (own::<View>(), "View"),
        (own::<i64>(), "i64"),
        (own::<Vec<NameRow>>(), "Vec<NameRow>"),
        (own::<&'static Vec<NameRow>>(), "Vec<NameRow>"),
        (own::<Vec<&'static NameRow>>(), "Vec<&NameRow>"),
        (own::<[NameRow; 3]>(), "[NameRow; 3]"),
        (own::<&'static [NameRow]>(), "[NameRow]"),
        (own::<(String, NameRow)>(), "(String, NameRow)"),
        (
            own::<BTreeMap<String, NameRow>>(),
            "BTreeMap<String, NameRow>",
        ),
        (own::<Option<Box<NameRow>>>(), "Option<Box<NameRow>>"),
        (own::<fn(NameRow) -> String>(), "fn(NameRow) -> String"),
        (own::<Box<dyn Debug>>(), "Box<dyn Debug>"),
        (own::<NameBox<NameRow>>(), "NameBox<NameRow>"),
        (
            own::<&'static NameBox<BTreeMap<String, *const NameRow>>>(),
            "NameBox<BTreeMap<String, *const NameRow>>",
        ),
        (own::<NameBox<NameBox<View>>>(), "NameBox<NameBox<View>>"),
        (own::<क्ष::Row>(), "Row"),
    ];
    for (got, want) in cases {
        assert_eq!(got, want);
    }
}

/// [`unqualified`] leaves out the qualifier of each run of the characters
/// of identifiers and `::`, keeping what follows its last `::`, though an
/// identifier has characters that are neither letters nor digits, as `‿`
/// and the combining mark of `क्ष` are. What isn't such a run is kept as it
/// is. Go: TestUnqualified.
#[test]
fn test_unqualified() {
    for (input, want) in [
        ("sheet::Row", "Row"),
        ("alloc::vec::Vec<sheet::Row>", "Vec<Row>"),
        (
            "std::collections::BTreeMap<a::Key, (a::Row, b::Col)>",
            "BTreeMap<Key, (Row, Col)>",
        ),
        ("&[sheet::Row; 3]", "&[Row; 3]"),
        ("a::a‿b::Row", "Row"),
        ("a::क्ष::Row", "Row"),
        ("Row", "Row"),
        ("", ""),
    ] {
        assert_eq!(unqualified(input), want, "unqualified({input:?})");
    }
}
