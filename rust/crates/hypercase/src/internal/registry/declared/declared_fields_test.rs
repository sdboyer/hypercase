// Ported from github.com/sdboyer/hypercase/internal/registry/declared_fields_test.go (25081a70).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go reaches each field of a registry type by reflection (goLeaves), and
// builds the entries that set one field each with reflect.New. Here each
// type lists its fields with leaves!, which destructures the type without
// `..`, so a field added to the type and not to its list doesn't compile;
// the entries are built from the type's Default. What encoding/json writes
// for an entry is what internal::json writes for its Serialize.
// Go's goLeaves panics on an unexported field and on a map whose keys
// aren't strings: the list names the fields, and only a map with String
// keys has leaves, so neither arises. Go's fakeT, which records what
// leaves reports, is the list of messages leaves returns.

use std::any::type_name;
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;

use super::{CONVERTER_FIELDS, type_entry};
use crate::internal::json;
use crate::internal::registry::{Converter, Output, Path, Perturbation, Type, TypeName};
use crate::internal::registrytest::{self, Populated};

/// TestConverterFields: declare compares each key of a converter's
/// registry entry across the registries that hold it, but for those that
/// may differ between them: CONVERTER_FIELDS has an entry for each other
/// key, by its name, and an entry's value moves when any key under its key
/// does, and with no other key. The keys are those encoding/json writes for
/// an entry with every field set, and each holds a leaf, which moves it.
#[test]
fn test_converter_fields() {
    // The entries are grouped by name. A package owns the converter or only
    // uses it, and the corpora that reach it, and the paths from them, are
    // each package's own.
    let exempt = ["name", "owned", "corpora", "paths"];
    let Value::Object(full) = registrytest::full::<Converter>() else {
        panic!("encoding/json writes a converter's registry entry as no object");
    };
    let keys: Vec<&str> = full.keys().map(String::as_str).collect();
    let (ls, mut errs) = leaves::<Converter>();
    errs.extend(unleaved::<Converter>(&ls));
    for l in &ls {
        for e in CONVERTER_FIELDS {
            let moved = (e.value)(&l.set) != (e.value)(&l.base);
            if moved != (e.name == l.top) {
                errs.push(format!(
                    "CONVERTER_FIELDS' {} entry moves with {}: {moved}, want {}",
                    e.name,
                    l.path,
                    e.name == l.top
                ));
            }
        }
    }
    for key in &keys {
        let compared = CONVERTER_FIELDS.iter().any(|e| e.name == *key);
        if compared && exempt.contains(key) {
            errs.push(format!(
                "a converter's {key} is compared, and exempt from comparison"
            ));
        } else if !compared && !exempt.contains(key) {
            errs.push(format!(
                "a converter's {key} is neither compared nor exempt from comparison.\nGive CONVERTER_FIELDS an entry for it, or exempt it here, saying why its entries may differ."
            ));
        }
    }
    for e in CONVERTER_FIELDS {
        if !keys.contains(&e.name) {
            errs.push(format!(
                "CONVERTER_FIELDS has an entry for {}, which no key of a converter's registry entry is",
                e.name
            ));
        }
    }
    for key in exempt {
        if !keys.contains(&key) {
            errs.push(format!(
                "{key} is exempt, and no key of a converter's registry entry"
            ));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// TestTypeEntry: declare compares a corpus type's registry entry across
/// the registries that hold it as type_entry shows it, which moves with
/// each key under the entry but those that may differ between them. Each
/// key encoding/json writes for an entry with every field set holds a leaf,
/// which moves it.
#[test]
fn test_type_entry() {
    // The entries are grouped by directory, and a package owns each
    // perturbation or doesn't.
    let exempt = ["dir", "perturbations[].owned"];
    let (ls, mut errs) = leaves::<Type>();
    errs.extend(unleaved::<Type>(&ls));
    let mut paths = Vec::new();
    for l in &ls {
        paths.push(l.path.as_str());
        let moved = type_entry(&l.set) != type_entry(&l.base);
        let want = !exempt.contains(&l.path.as_str());
        if moved != want {
            errs.push(format!(
                "type_entry moves with a corpus type's {}: {moved}, want {want}.\nShow the key in type_entry, or exempt it here, saying why its entries may differ.",
                l.path
            ));
        }
    }
    for p in exempt {
        if !paths.contains(&p) {
            errs.push(format!(
                "{p} is exempt, and no key of a corpus type's registry entry"
            ));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// TestLeaves: leaves finds each key as encoding/json writes it, through
/// nested structs, optional values, lists and maps, an embedded struct's
/// keys among its parent's, a field encoded by another name than its own,
/// and a key left out where its value is empty, and fails on a field
/// encoding/json doesn't write.
///
/// Rust has no embedding and no tags, so the entry's `Serialize` writes
/// what encoding/json writes for Go's entry: its embedded struct's `e`
/// among its keys, `Plain` and `Opts` by their Go names, the field tagged
/// `-,` as `-`, and `Opts` and `count`, whose tags say omitempty, left out
/// where they are empty.
#[test]
fn test_leaves() {
    let (ls, errs) = leaves::<Entry>();
    assert!(errs.is_empty(), "leaves of the entry: {errs:?}");
    let got: Vec<String> = ls.iter().map(|l| format!("{} {}", l.top, l.path)).collect();
    let want = [
        "e e",
        "Plain Plain",
        "Opts Opts",
        "- -",
        "nested nested.a",
        "nested nested.b[]",
        "ptr ptr.a",
        "ptr ptr.b[]",
        "list list[].a",
        "list list[].b[]",
        "map map.*.a",
        "map map.*.b[]",
        "scalars scalars.*",
        "count count",
    ];
    assert_eq!(got, want, "leaves");

    let (_, errs) = leaves::<Hidden>();
    let want = format!(
        "the field hidden, of {}, moves no key of what encoding/json writes, so it is no key of the registry's: give it one, or remove it",
        type_name::<Hidden>()
    );
    assert!(
        errs.contains(&want),
        "leaves of a field encoding/json doesn't write: got {errs:?}, want {want:?}"
    );
}

/// Go: TestLeaves' inner.
#[derive(Clone, Default, Serialize)]
struct Inner {
    a: String,
    b: Vec<bool>,
}

/// Go: TestLeaves' entry, with its embedded struct's field `e` among its
/// own.
#[derive(Clone, Default, Serialize)]
struct Entry {
    e: String,
    #[serde(rename = "Plain")]
    plain: String,
    #[serde(rename = "Opts", skip_serializing_if = "json::is_empty")]
    opts: String,
    #[serde(rename = "-")]
    dash: String,
    nested: Inner,
    ptr: Option<Inner>,
    list: Vec<Inner>,
    map: BTreeMap<String, Inner>,
    scalars: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "json::is_empty")]
    count: i64,
}

/// Go: TestLeaves' hidden, whose field Hidden is tagged `json:"-"`: it
/// serializes `shown` alone.
#[derive(Clone, Default, Serialize)]
struct Hidden {
    shown: String,
    #[serde(skip)]
    hidden: String,
}

/// A key of a registry entry that holds no other keys, by its path in what
/// encoding/json writes for the entry: `parent.key`, `parent[].key` under a
/// list, and `parent.*.key` under a map. `top` is the entry's key it is
/// under. Go: leaf.
struct Leaf<T> {
    path: String,
    top: String,
    /// An entry whose lists, maps and optional values on the way to the
    /// leaf hold one element each, with every field at its default, and
    /// `set` is `base` with the leaf, too, not at its default. So `set`
    /// moves from `base` by the leaf alone, and not by a container gaining
    /// its element.
    base: T,
    set: T,
}

/// The leaves of a struct type: for each field it reaches through structs,
/// optional values, lists and maps, the one key of what encoding/json
/// writes that setting the field moves, and a message for each field that
/// moves no key, or more than one. Go: leaves, which reports them through
/// its testing.TB.
fn leaves<T: Leaves + Serialize>() -> (Vec<Leaf<T>>, Vec<String>) {
    let typ = type_name::<T>();
    let mut ls = Vec::new();
    let mut errs = Vec::new();
    for g in T::go_leaves() {
        let moved = moved_keys(&json_of(&g.base), &json_of(&g.set), "");
        match moved.as_slice() {
            [] => errs.push(format!(
                "the field {}, of {typ}, moves no key of what encoding/json writes, so it is no key of the registry's: give it one, or remove it",
                g.field
            )),
            [path] => {
                let top = path.replacen("[]", ".", 1);
                let top = top.split('.').next().unwrap_or_default().to_owned();
                ls.push(Leaf {
                    path: path.clone(),
                    top,
                    base: g.base,
                    set: g.set,
                });
            }
            _ => errs.push(format!(
                "the field {}, of {typ}, moves the keys [{}] of what encoding/json writes, and a leaf is one key",
                g.field,
                moved.join(" ")
            )),
        }
    }
    (ls, errs)
}

/// A message for each key of what encoding/json writes for `T`, with every
/// field set, that holds no leaf: a key with no scalar under it, as a map
/// of empty structs, which no leaf moves, so no comparison of leaves
/// checks it. Go: unleaved.
fn unleaved<T: Populated>(ls: &[Leaf<T>]) -> Vec<String> {
    registrytest::key_paths::<T>()
        .into_iter()
        .filter(|k| {
            !ls.iter().any(|l| {
                l.path == *k
                    || l.path.starts_with(&format!("{k}."))
                    || l.path.starts_with(&format!("{k}[]"))
            })
        })
        .map(|k| {
            format!(
                "the key {k}, of what encoding/json writes for {}, holds no leaf, so no test of its leaves can tell whether declare compares it.\nGive it a scalar to hold, as a string, a bool or a number, under it.",
                type_name::<T>()
            )
        })
        .collect()
}

/// A field a type reaches, by its path of field names, with an entry of
/// the type that holds it at its default, `base`, and one that holds it
/// set. Go: goLeaf.
struct GoLeaf<T> {
    field: String,
    base: T,
    set: T,
}

/// A type whose fields the tests reach, through structs, optional values,
/// lists and maps with string keys, to scalars. Go: goLeaves, by
/// reflection over any type.
trait Leaves: Sized {
    /// The fields the type reaches, in order, each with the values that
    /// hold it at its default and set. A scalar is one, with no path.
    fn go_leaves() -> Vec<GoLeaf<Self>>;
}

/// A scalar's one leaf: its default, and a value that isn't. Go: the leaf
/// goLeaves gives a scalar, set by nonZero.
fn scalar<T: Default>(set: T) -> Vec<GoLeaf<T>> {
    vec![GoLeaf {
        field: String::new(),
        base: T::default(),
        set,
    }]
}

impl Leaves for String {
    fn go_leaves() -> Vec<GoLeaf<String>> {
        scalar("x".to_owned())
    }
}

impl Leaves for bool {
    fn go_leaves() -> Vec<GoLeaf<bool>> {
        scalar(true)
    }
}

impl Leaves for i64 {
    fn go_leaves() -> Vec<GoLeaf<i64>> {
        scalar(1)
    }
}

/// A list's leaves are its element's, in a list of one.
impl<T: Leaves> Leaves for Vec<T> {
    fn go_leaves() -> Vec<GoLeaf<Vec<T>>> {
        T::go_leaves()
            .into_iter()
            .map(|sub| GoLeaf {
                field: sub.field,
                base: vec![sub.base],
                set: vec![sub.set],
            })
            .collect()
    }
}

/// An optional value's leaves are its value's, present. Go: a pointer's,
/// to its element.
impl<T: Leaves> Leaves for Option<T> {
    fn go_leaves() -> Vec<GoLeaf<Option<T>>> {
        T::go_leaves()
            .into_iter()
            .map(|sub| GoLeaf {
                field: sub.field,
                base: Some(sub.base),
                set: Some(sub.set),
            })
            .collect()
    }
}

/// A map's leaves are its element's, under the one key `*`.
impl<T: Leaves> Leaves for BTreeMap<String, T> {
    fn go_leaves() -> Vec<GoLeaf<BTreeMap<String, T>>> {
        T::go_leaves()
            .into_iter()
            .map(|sub| GoLeaf {
                field: sub.field,
                base: BTreeMap::from([("*".to_owned(), sub.base)]),
                set: BTreeMap::from([("*".to_owned(), sub.set)]),
            })
            .collect()
    }
}

/// The leaves of the field `name` of a struct `S`, which `put` sets in an
/// entry at its default.
fn field<S: Default, F: Leaves>(name: &str, put: fn(&mut S, F)) -> Vec<GoLeaf<S>> {
    F::go_leaves()
        .into_iter()
        .map(|sub| {
            let with = |v: F| {
                let mut s = S::default();
                put(&mut s, v);
                s
            };
            GoLeaf {
                field: if sub.field.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}.{}", sub.field)
                },
                base: with(sub.base),
                set: with(sub.set),
            }
        })
        .collect()
}

/// Gives a struct type its [`Leaves`] from the list of its fields, in
/// order. The list destructures the type without `..`, so it names every
/// field.
macro_rules! leaves {
    ($ty:ident { $($f:ident),* $(,)? }) => {
        impl Leaves for $ty {
            fn go_leaves() -> Vec<GoLeaf<$ty>> {
                let _names_every_field = |v: $ty| {
                    let $ty { $($f: _),* } = v;
                };
                let mut out = Vec::new();
                $(out.extend(field(stringify!($f), |s: &mut $ty, v| s.$f = v));)*
                out
            }
        }
    };
}

leaves!(Converter {
    name,
    description,
    input,
    product,
    owned,
    file,
    corpora,
    paths,
    outputs,
    product_files,
});

leaves!(Type {
    dir,
    description,
    r#type,
    perturbations,
});

leaves!(TypeName { spelling, path });

leaves!(Perturbation {
    name,
    description,
    gives,
    keeps,
    probe,
    owned,
});

leaves!(Path { corpus, converters });

leaves!(Output {
    pattern,
    description,
    inputs,
});

leaves!(Inner { a, b });

leaves!(Entry {
    e,
    plain,
    opts,
    dash,
    nested,
    ptr,
    list,
    map,
    scalars,
    count,
});

leaves!(Hidden { shown, hidden });

/// What encoding/json writes for `v`, read back as Go's `any`. Go: jsonOf.
fn json_of(v: &impl Serialize) -> Value {
    let data = json::marshal(v).expect("an entry encodes");
    serde_json::from_slice(&data).expect("serde_json reads what it writes")
}

/// The paths of the deepest keys whose values differ between two JSON
/// values, as leaves names them. Equal values are Go's reflect.DeepEqual
/// of what encoding/json decodes into an `any`. Go: movedKeys.
fn moved_keys(a: &Value, b: &Value, path: &str) -> Vec<String> {
    if let (Value::Object(am), Value::Object(bm)) = (a, b) {
        let ks: BTreeSet<&String> = am.keys().chain(bm.keys()).collect();
        let mut out = Vec::new();
        for k in ks {
            let p = if path.is_empty() {
                k.clone()
            } else {
                format!("{path}.{k}")
            };
            match (am.get(k), bm.get(k)) {
                (Some(av), Some(bv)) => out.extend(moved_keys(av, bv, &p)),
                _ => out.push(p),
            }
        }
        return out;
    }
    if let (Value::Array(al), Value::Array(bl)) = (a, b)
        && al.len() == bl.len()
    {
        let mut out = Vec::new();
        for (av, bv) in al.iter().zip(bl) {
            for p in moved_keys(av, bv, &format!("{path}[]")) {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        return out;
    }
    if a == b {
        return Vec::new();
    }
    vec![path.to_owned()]
}
