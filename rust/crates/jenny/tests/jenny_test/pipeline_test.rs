// Ported from github.com/sdboyer/jenny/pipeline_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::{Error, File, Jenny, bytes_mapper, new_file, pipeline};

use crate::common::{Type, ab, contents, is, m2m, m2o, must_gen, o2o, paths, ty};

/// Go: TestPipeline.
#[test]
fn test_pipeline() {
    let j = pipeline([
        ty().new("O2O", o2o),
        ty().new("M2O", m2o),
        ty().new("M2M", m2m),
    ]);
    assert_eq!(
        paths(&must_gen(&j, &ab())),
        ["a.o2o", "b.o2o", "index.m2o", "a.m2m", "b.m2m"]
    );
}

/// Go: TestPipelineCollisions.
#[test]
fn test_pipeline_collisions() {
    let upper =
        |_: &Type| -> Result<Option<File>, Error> { Ok(Some(new_file("A.o2o", "", &[]).into())) };
    let tests: Vec<(&str, Jenny<'_, Type>)> = vec![
        (
            "exact",
            pipeline([ty().new("One", o2o), ty().new("Two", o2o)]),
        ),
        (
            "case-insensitive",
            pipeline([ty().new("One", o2o), ty().new("Upper", upper)]),
        ),
    ];
    for (name, j) in tests {
        assert!(
            j.generate(&ab()).is_err(),
            "{name}: expected path collision error"
        );
    }
}

/// Go: TestPipelineCollectsAllErrors.
#[test]
fn test_pipeline_collects_all_errors() {
    let (e1, e2) = (Error::new("e1"), Error::new("e2"));
    let j = pipeline([
        ty().new("One", |_: &Type| -> Result<Option<File>, Error> {
            Err(e1.clone())
        }),
        ty().new("Two", |_: &[Type]| -> Result<Option<File>, Error> {
            Err(e2.clone())
        }),
    ]);
    let err = j.generate(&ab()).unwrap_err();
    assert!(
        is(&err, &e1) && is(&err, &e2),
        "expected both errors, got {err}"
    );
}

/// Go: TestGroupForms.
#[test]
fn test_group_forms() {
    let header = bytes_mapper(|_: &File, data: Vec<u8>| {
        let mut out = b"// gen\n".to_vec();
        out.extend(data);
        Ok(out)
    });
    let tests: Vec<(&str, Jenny<'_, Type>, Jenny<'_, Type>)> = vec![
        (
            "Prefix",
            jenny::prefix("p", [ty().new("O2O", o2o), ty().new("M2O", m2o)]),
            pipeline([ty().new("O2O", o2o), ty().new("M2O", m2o)]).prefix("p"),
        ),
        (
            "Map",
            jenny::map(header.clone(), [ty().new("O2O", o2o), ty().new("M2O", m2o)]),
            pipeline([ty().new("O2O", o2o), ty().new("M2O", m2o)]).map(header),
        ),
    ];
    for (name, group, chained) in tests {
        assert_eq!(
            contents(&must_gen(&group, &ab())),
            contents(&must_gen(&chained, &ab())),
            "{name}: group and chained forms differ"
        );
    }
}
