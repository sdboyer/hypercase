// Ported from github.com/sdboyer/jenny/prefixby_test.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use jenny::{Error, File, Jenny, bytes_mapper, new_file, pipeline};

use crate::adapt_test::{gr, groups};
use crate::common::{
    Group, Type, ab, contents, is, m2m, m2o, must_gen, nothing, o2m, o2o, paths, strmap, ty,
};

/// dirOf places each Type under a directory named for it.
pub(crate) fn dir_of(t: &Type) -> String {
    format!("d{}", t.name)
}

/// Go: TestPrefixByPlacesEachInput.
#[test]
fn test_prefix_by_places_each_input() {
    let tests: Vec<(&str, Jenny<'_, Type>, BTreeMap<String, String>)> = vec![
        (
            "one to one",
            ty().prefix_by(dir_of, [ty().new("O2O", o2o)]),
            strmap(&[("da/a.o2o", "a"), ("db/b.o2o", "b")]),
        ),
        (
            "one to many",
            ty().prefix_by(dir_of, [ty().new("O2M", o2m)]),
            strmap(&[
                ("da/a.o2m.1", "a"),
                ("da/a.o2m.2", "a"),
                ("db/b.o2m.1", "b"),
                ("db/b.o2m.2", "b"),
            ]),
        ),
        // A many-input jenny is called once per input, with that input
        // alone.
        (
            "many to one",
            ty().prefix_by(dir_of, [ty().new("M2O", m2o)]),
            strmap(&[("da/index.m2o", "a"), ("db/index.m2o", "b")]),
        ),
        (
            "many to many",
            ty().prefix_by(dir_of, [ty().new("M2M", m2m)]),
            strmap(&[("da/a.m2m", "a"), ("db/b.m2m", "b")]),
        ),
        (
            "pipeline",
            ty().prefix_by(dir_of, [ty().new("O2O", o2o), ty().new("M2O", m2o)]),
            strmap(&[
                ("da/a.o2o", "a"),
                ("da/index.m2o", "a"),
                ("db/b.o2o", "b"),
                ("db/index.m2o", "b"),
            ]),
        ),
    ];
    for (name, j, want) in tests {
        assert_eq!(contents(&must_gen(&j, &ab())), want, "{name}");
    }
}

/// A many-input jenny that should see every input goes beside PrefixBy.
/// Go: TestPrefixByManyInputBeside.
#[test]
fn test_prefix_by_many_input_beside() {
    let j = pipeline([
        ty().prefix_by(dir_of, [ty().new("O2O", o2o)]),
        ty().new("M2O", m2o),
    ]);
    assert_eq!(
        contents(&must_gen(&j, &ab())),
        strmap(&[("da/a.o2o", "a"), ("db/b.o2o", "b"), ("index.m2o", "a,b")])
    );
}

/// Go: TestPrefixByKeepsFrom.
#[test]
fn test_prefix_by_keeps_from() {
    for f in must_gen(&ty().prefix_by(dir_of, [ty().new("O2O", o2o)]), &ab()).iter() {
        assert_eq!(f.from_string(), "O2O", "{}: From", f.path());
    }
}

/// Go: TestPrefixByOrdering.
#[test]
fn test_prefix_by_ordering() {
    let upper = bytes_mapper(|f: &File, _: Vec<u8>| Ok(f.path().to_uppercase().into_bytes()));
    let o = ty().new("O2O", o2o);
    let tests: Vec<(&str, Jenny<'_, Type>, BTreeMap<String, String>)> = vec![
        (
            "Prefix outside",
            ty().prefix_by(dir_of, [o.clone()]).prefix("go"),
            strmap(&[("go/da/a.o2o", "a")]),
        ),
        (
            "Prefix inside",
            ty().prefix_by(dir_of, [o.clone().prefix("go")]),
            strmap(&[("da/go/a.o2o", "a")]),
        ),
        (
            "nested",
            ty().prefix_by(
                |_: &Type| "outer".to_owned(),
                [ty().prefix_by(dir_of, [o.clone()])],
            ),
            strmap(&[("outer/da/a.o2o", "a")]),
        ),
        // Map sees paths as they are where it's applied.
        (
            "Map inside",
            ty().prefix_by(dir_of, [o.clone().map(upper.clone())]),
            strmap(&[("da/a.o2o", "A.O2O")]),
        ),
        (
            "Map outside",
            ty().prefix_by(dir_of, [o.clone()]).map(upper),
            strmap(&[("da/a.o2o", "DA/A.O2O")]),
        ),
        (
            "With",
            o.clone()
                .with([|j: Jenny<'static, Type>| ty().prefix_by(dir_of, [j])])
                .prefix("go"),
            strmap(&[("go/da/a.o2o", "a")]),
        ),
    ];
    for (name, j, want) in tests {
        assert_eq!(contents(&must_gen(&j, &ab()[..1])), want, "{name}");
    }
}

/// PrefixBy sees the inputs it's given: inside Adapt, the adapted inputs;
/// outside it, the parent's. Go: TestPrefixByAdapt.
#[test]
fn test_prefix_by_adapt() {
    let split = |g: &Group| -> Result<Vec<Type>, Error> { Ok(g.types.clone()) };
    let group_dir = |g: &Group| g.name.clone();
    let tests: Vec<(&str, Jenny<'_, Group>, Vec<&str>)> = vec![
        (
            "inside",
            gr().adapt(split, [ty().prefix_by(dir_of, [ty().new("M2O", m2o)])]),
            vec!["da/index.m2o", "db/index.m2o", "dc/index.m2o"],
        ),
        (
            "outside",
            gr().prefix_by(group_dir, [gr().adapt(split, [ty().new("M2O", m2o)])]),
            vec!["g1/index.m2o", "g2/index.m2o"],
        ),
        (
            "both",
            gr().prefix_by(
                group_dir,
                [gr().adapt(split, [ty().prefix_by(dir_of, [ty().new("M2O", m2o)])])],
            ),
            vec!["g1/da/index.m2o", "g1/db/index.m2o", "g2/dc/index.m2o"],
        ),
    ];
    for (name, j, want) in tests {
        assert_eq!(paths(&must_gen(&j, &groups())), want, "{name}");
    }
}

/// For every directory Prefix accepts, PrefixBy places files exactly where
/// Prefix does, and it rejects every directory Prefix rejects. Go:
/// TestPrefixByMatchesPrefix.
#[test]
fn test_prefix_by_matches_prefix() {
    let j = ty().new("O2O", o2o);
    for dir in [
        "", ".", "./", "a", "a/b", "a/", "./a", "a/../b", "a/..", "a//b", r"pkg\api", "C:",
        "C:/pkg", "/abs", "..", "../up", "a/../..", "nul", "pkg/aux",
    ] {
        let want = j.clone().prefix(dir).generate(&ab());
        let got = ty()
            .prefix_by(move |_: &Type| dir.to_owned(), [j.clone()])
            .generate(&ab());
        match (want, got) {
            (Ok(want), Ok(got)) => assert_eq!(paths(&want), paths(&got), "{dir:?}"),
            (Err(_), Err(_)) => {}
            (want, got) => panic!(
                "{dir:?}: Prefix error {:?}, PrefixBy error {:?}",
                want.err().map(|e| e.to_string()),
                got.err().map(|e| e.to_string())
            ),
        }
    }
}

/// Go: TestPrefixByEmptyIsNoPrefix.
#[test]
fn test_prefix_by_empty_is_no_prefix() {
    let dir = |t: &Type| {
        if t.name == "a" {
            return String::new();
        }
        dir_of(t)
    };
    assert_eq!(
        paths(&must_gen(
            &ty().prefix_by(dir, [ty().new("O2O", o2o)]),
            &ab()
        )),
        ["a.o2o", "db/b.o2o"]
    );
}

/// Go: TestPrefixByInvalidDir.
#[test]
fn test_prefix_by_invalid_dir() {
    let dir = |t: &Type| {
        if t.name == "b" {
            return "../up".to_owned();
        }
        dir_of(t)
    };
    let j = ty().new("O2O", o2o);

    let err = ty()
        .prefix_by(dir, [j.clone()])
        .generate(&ab())
        .unwrap_err();
    let want = r#"PrefixBy: ../up: File paths must be clean and slash-separated, with no '.', '..' or empty elements and no backslashes for input "b""#;
    assert_eq!(err.to_string(), want);

    // Without InputName, errors aren't labeled with an input.
    let err = jenny::r#for::<Type>([])
        .prefix_by(dir, [j])
        .generate(&ab())
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        want.strip_suffix(r#" for input "b""#).unwrap()
    );

    // The directory is checked even for an input that generates nothing.
    let nothing = ty().new("Nothing", nothing::<Type>);
    assert!(
        ty().prefix_by(dir, [nothing]).generate(&ab()).is_err(),
        "expected error for invalid directory"
    );
}

/// Go: TestPrefixByErrors.
#[test]
fn test_prefix_by_errors() {
    let (e1, e2) = (Error::new("e1"), Error::new("e2"));
    let j = ty().new("Fails", |t: &Type| -> Result<Option<File>, Error> {
        if t.name == "a" {
            return Err(e1.clone());
        }
        Err(e2.clone())
    });
    let err = ty()
        .prefix_by(dir_of, [j.clone()])
        .generate(&ab())
        .unwrap_err();
    assert!(
        is(&err, &e1) && is(&err, &e2),
        "expected both errors, got {err}"
    );
    // Errors from the jennies are labeled once, by the jennies themselves.
    assert_eq!(
        err.to_string(),
        "Fails: e1 for input \"a\"\nFails: e2 for input \"b\""
    );

    let bad = |t: &Type| {
        if t.name == "a" {
            return "/abs".to_owned();
        }
        dir_of(t)
    };
    let err = ty().prefix_by(bad, [j]).generate(&ab()).unwrap_err();
    assert!(
        !is(&err, &e1)
            && is(&err, &e2)
            && err
                .to_string()
                .contains(r#"PrefixBy: /abs: File paths must be relative for input "a""#),
        "expected the directory error for a and e2 for b, got {err}"
    );
}

/// Go: TestPrefixByCollisions.
#[test]
fn test_prefix_by_collisions() {
    type Dir = Box<dyn Fn(&Type) -> String + Send + Sync>;
    let tests: Vec<(&str, Dir)> = vec![
        ("same dir", Box::new(|_: &Type| "same".to_owned())),
        (
            "case-insensitive",
            Box::new(|t: &Type| {
                match t.name.as_str() {
                    "a" => "dir",
                    "b" => "DIR",
                    _ => "",
                }
                .to_owned()
            }),
        ),
        ("both empty", Box::new(|_: &Type| String::new())),
    ];
    for (name, dir) in tests {
        let err = ty().prefix_by(dir, [ty().new("M2O", m2o)]).generate(&ab());
        assert!(
            matches!(&err, Err(err) if err.to_string().contains("index.m2o from jennies: 'M2O', 'M2O'")),
            "{name}: expected path collision error, got {:?}",
            err.map(|fl| paths(&fl))
        );
    }

    // PrefixBy's files share a namespace with its siblings in a pipeline.
    let j = pipeline([
        ty().prefix_by(dir_of, [ty().new("O2O", o2o)]),
        ty().new("Other", |_: &[Type]| -> Result<Option<File>, Error> {
            Ok(Some(new_file("da/a.o2o", "", &[]).into()))
        }),
    ]);
    assert!(
        j.generate(&ab()).is_err(),
        "expected path collision error with a sibling"
    );
}

/// Go: TestPrefixByNoInputsNoCall.
#[test]
fn test_prefix_by_no_inputs_no_call() {
    let called = AtomicBool::new(false);
    let j = ty().prefix_by(
        |_: &Type| {
            called.store(true, Ordering::Relaxed);
            "d".to_owned()
        },
        [
            ty().new("M2O", |_: &[Type]| -> Result<Option<File>, Error> {
                called.store(true, Ordering::Relaxed);
                Ok(None)
            }),
        ],
    );
    must_gen(&j, &[]);
    assert!(
        !called.load(Ordering::Relaxed),
        "PrefixBy ran with zero inputs"
    );
}
