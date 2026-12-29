// Ported from github.com/sdboyer/jenny/jenny_test.go (f3af700).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::atomic::{AtomicBool, Ordering};

use jenny::{Bytes, Error, File, FileMapper, Files, Jenny, bytes_mapper, new_file, pipeline};

use crate::common::{Type, ab, contents, is, m2m, m2o, must_gen, o2m, o2o, paths, strmap, ty};

/// Go: TestNewArities.
#[test]
fn test_new_arities() {
    let tests: Vec<(&str, Jenny<'_, Type>, Vec<&str>)> = vec![
        ("o2o", ty().new("O2O", o2o), vec!["a.o2o", "b.o2o"]),
        (
            "o2m",
            ty().new("O2M", o2m),
            vec!["a.o2m.1", "a.o2m.2", "b.o2m.1", "b.o2m.2"],
        ),
        ("m2o", ty().new("M2O", m2o), vec!["index.m2o"]),
        ("m2m", ty().new("M2M", m2m), vec!["a.m2m", "b.m2m"]),
    ];
    for (name, j, want) in tests {
        let fl = must_gen(&j, &ab());
        assert_eq!(paths(&fl), want, "{name}: paths");
        for f in fl.iter() {
            assert_eq!(
                f.from_string(),
                name.to_uppercase(),
                "{name}: {}: From",
                f.path()
            );
        }
    }

    let got = &contents(&must_gen(&ty().new("M2O", m2o), &ab()))["index.m2o"];
    assert_eq!(got, "a,b", "many-input jenny got inputs");
}

/// Go: TestNewEmptyOutputs.
#[test]
fn test_new_empty_outputs() {
    let tests: Vec<(&str, Jenny<'_, Type>)> = vec![
        (
            "nil File",
            ty().new("x", |_: &Type| -> Result<Option<File>, Error> { Ok(None) }),
        ),
        (
            "nil Files",
            ty().new("x", |_: &Type| -> Result<Files, Error> {
                Ok(Files::default())
            }),
        ),
        (
            "m2o nil File",
            ty().new("x", |_: &[Type]| -> Result<Option<File>, Error> {
                Ok(None)
            }),
        ),
    ];
    for (name, j) in tests {
        let fl = must_gen(&j, &ab());
        assert!(
            fl.is_empty(),
            "{name}: expected no files, got {:?}",
            paths(&fl)
        );
    }
}

/// Go: TestNoInputsNoCall.
#[test]
fn test_no_inputs_no_call() {
    let called = AtomicBool::new(false);
    let j = ty().new("M2O", |_: &[Type]| -> Result<Option<File>, Error> {
        called.store(true, Ordering::Relaxed);
        Ok(None)
    });
    must_gen(&j, &[]);
    assert!(
        !called.load(Ordering::Relaxed),
        "many-input jenny was called with zero inputs"
    );
}

/// Go: TestZeroJenny.
#[test]
fn test_zero_jenny() {
    let j: Jenny<'_, Type> = Jenny::default();
    let fl = must_gen(&j, &ab());
    assert!(fl.is_empty(), "zero Jenny generated {:?}", paths(&fl));
}

/// [`Jenny::is_zero`] is true of the zero Jenny and its clones alone: a
/// Jenny made by New, or made from the zero Jenny by a decorator or a
/// pipeline, is not zero, as Go's `reflect.Value.IsZero` reports. Go has no
/// test of its own: the zero Jenny is a Go value, read by reflection.
#[test]
fn test_is_zero() {
    let zero: Jenny<'_, Type> = Jenny::default();
    let made = ty().new("Made", o2o);
    for (name, j, want) in [
        ("the zero Jenny", zero.clone(), true),
        ("a clone of the zero Jenny", zero.clone().clone(), true),
        ("a Jenny made by New", made.clone(), false),
        (
            "a clone of a Jenny made by New",
            made.clone().clone(),
            false,
        ),
        ("the zero Jenny, prefixed", zero.clone().prefix("x"), false),
        (
            "the zero Jenny, wrapped",
            zero.clone().with([|j: Jenny<'static, Type>| j]),
            false,
        ),
        (
            "a pipeline of the zero Jenny",
            pipeline([zero.clone()]),
            false,
        ),
        ("an empty pipeline", pipeline([]), false),
    ] {
        assert_eq!(j.is_zero(), want, "{name}: is_zero");
    }
}

/// Go: TestNewEmptyNamePanics.
#[test]
#[should_panic(expected = "jenny: New requires a non-empty name")]
fn test_new_empty_name_panics() {
    ty().new("", o2o);
}

/// Go: TestNewErrors.
#[test]
fn test_new_errors() {
    let boom = Error::new("boom");
    let j = ty().new("Fails", |t: &Type| -> Result<Option<File>, Error> {
        if t.name == "b" {
            return Err(boom.clone());
        }
        Ok(Some(new_file(t.name.as_str(), "", &[]).into()))
    });
    let err = j.generate(&ab()).unwrap_err();
    assert!(is(&err, &boom), "expected wrapped boom, got {err}");
    assert_eq!(err.to_string(), r#"Fails: boom for input "b""#);

    // Without InputName, errors aren't labeled with an input.
    let err = jenny::r#for::<Type>([])
        .new("Fails", |_: &Type| -> Result<Option<File>, Error> {
            Err(boom.clone())
        })
        .generate(&ab()[..1])
        .unwrap_err();
    assert_eq!(err.to_string(), "Fails: boom");
}

/// Go: TestNewInvalidFiles. Go's case "nil in Files" has no counterpart: a
/// Files cannot hold a nil.
#[test]
fn test_new_invalid_files() {
    let tests: Vec<(&str, Jenny<'_, Type>)> = vec![
        (
            "case-insensitive duplicate paths",
            ty().new("Dupes", |_: &[Type]| -> Result<Files, Error> {
                Ok(Files(vec![
                    new_file("x", "", &[]).into(),
                    new_file("X", "", &[]).into(),
                ]))
            }),
        ),
        // None is the only "nothing generated"; an empty path is a mistake.
        (
            "zero Bytes",
            ty().new("x", |_: &Type| -> Result<Option<File>, Error> {
                Ok(Some(Bytes::default().into()))
            }),
        ),
    ];
    for (name, j) in tests {
        assert!(j.generate(&ab()).is_err(), "{name}: expected error");
    }
}

/// Go: TestNewDoesNotMutateGenOutput.
#[test]
fn test_new_does_not_mutate_gen_output() {
    let cached = Files(vec![new_file("a", "", &[]).into()]);
    let j = ty().new("Cached", |_: &Type| -> Result<Files, Error> {
        Ok(cached.clone())
    });
    for _ in 0..3 {
        let fl = must_gen(&j, &ab()[..1]);
        assert_eq!(fl[0].from_string(), "Cached");
    }
    assert!(
        cached[0].from().is_empty(),
        "gen func's returned Files were mutated: From is {:?}",
        cached[0].from_string()
    );
}

/// Go: TestWrappersApplyInOrder.
#[test]
fn test_wrappers_apply_in_order() {
    let suffix = |s: &'static str| -> FileMapper<'static> {
        bytes_mapper(move |_: &File, mut data: Vec<u8>| {
            data.extend_from_slice(s.as_bytes());
            Ok(data)
        })
    };
    let user_wrap = |j: Jenny<'static, Type>| j.prefix("user");

    let j = ty()
        .new("O2O", o2o)
        .prefix("a")
        .map(suffix("+1"))
        .prefix("b")
        .map(suffix("+2"))
        .with([user_wrap]);
    assert_eq!(
        contents(&must_gen(&j, &ab()[..1])),
        strmap(&[("user/b/a/a.o2o", "a+1+2")])
    );

    // wrappers are transparent in From
    assert_eq!(must_gen(&j, &ab()[..1])[0].from_string(), "O2O");
}

/// Go: TestMapError.
#[test]
fn test_map_error() {
    let boom = Error::new("boom");
    let j = ty()
        .new("O2O", o2o)
        .map(|_: File| -> Result<File, Error> { Err(boom.clone()) });
    let err = j.generate(&ab()).unwrap_err();
    assert!(is(&err, &boom), "expected wrapped boom, got {err}");
}

/// Go: TestGenerateFS.
#[test]
fn test_generate_fs() {
    let jfs = ty().new("M2M", m2m).generate_fs(&ab()).unwrap();
    assert_eq!(paths(&jfs.as_files()), ["a.m2m", "b.m2m"]);
}
