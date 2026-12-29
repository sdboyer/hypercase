// Ported from github.com/sdboyer/jenny/adapt_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::atomic::{AtomicBool, Ordering};

use jenny::{Builder, Error, File, Jenny, new_file, pipeline};

use crate::common::{Group, Type, describe, is, m2o, must_gen, o2o, paths, ty, typ};

pub fn gr() -> Builder<'static, Group> {
    jenny::r#for([jenny::input_name(|g: &Group| g.name.clone())])
}

pub fn groups() -> Vec<Group> {
    vec![
        Group {
            name: "g1".to_owned(),
            types: vec![typ("a"), typ("b")],
        },
        Group {
            name: "g2".to_owned(),
            types: vec![typ("c")],
        },
    ]
}

/// Go: TestAdaptArities.
#[test]
fn test_adapt_arities() {
    // Each adapter is paired with an identical subtree containing a
    // many-input jenny, whose output reveals how many times the subtree ran
    // and with which inputs.
    let index = |ts: &[Type]| -> Result<Option<File>, Error> {
        let names: Vec<&str> = ts.iter().map(|t| t.name.as_str()).collect();
        let joined = names.join(",");
        Ok(Some(
            new_file(format!("index-{joined}"), joined, &[]).into(),
        ))
    };
    let first = |g: &Group| -> Result<Type, Error> { Ok(g.types[0].clone()) };
    let split = |g: &Group| -> Result<Vec<Type>, Error> { Ok(g.types.clone()) };
    let merge = |gs: &[Group]| -> Result<Type, Error> {
        let names: Vec<&str> = gs.iter().map(|g| g.name.as_str()).collect();
        Ok(typ(&names.join("+")))
    };
    let split_all = |gs: &[Group]| -> Result<Vec<Type>, Error> {
        Ok(gs.iter().flat_map(|g| g.types.clone()).collect())
    };

    let tests: Vec<(&str, Jenny<'_, Group>, Vec<&str>)> = vec![
        (
            "one to one",
            gr().adapt(first, [ty().new("Index", index)]),
            vec!["index-a", "index-c"],
        ),
        (
            "one to many",
            gr().adapt(split, [ty().new("Index", index)]),
            vec!["index-a,b", "index-c"],
        ),
        (
            "many to one",
            gr().adapt(merge, [ty().new("Index", index)]),
            vec!["index-g1+g2"],
        ),
        (
            "many to many",
            gr().adapt(split_all, [ty().new("Index", index)]),
            vec!["index-a,b,c"],
        ),
    ];
    for (name, j, want) in tests {
        assert_eq!(paths(&must_gen(&j, &groups())), want, "{name}");
    }
}

/// Go: TestAdaptSubtreeIsNotSpecial.
#[test]
fn test_adapt_subtree_is_not_special() {
    let sub = pipeline([ty().new("O2O", o2o), ty().new("M2O", m2o).prefix("idx")]);
    let direct = must_gen(&sub, &groups()[0].types);
    let adapted = must_gen(
        &gr().adapt(
            |g: &Group| -> Result<Vec<Type>, Error> { Ok(g.types.clone()) },
            [sub],
        ),
        &groups()[..1],
    );
    assert_eq!(describe(&direct), describe(&adapted));
}

/// Go: TestAdaptDropsNil. Go's subtests "pointer" and "interface", of nil
/// As dropped, have no counterpart: a Rust value is never nil. A
/// many-output adapter that produces no As is the filter that remains.
#[test]
fn test_adapt_drops_nil() {
    // non-nilable kept
    let j = gr().adapt(
        |_: &Group| -> Result<Type, Error> { Ok(Type::default()) },
        [ty().new("Z", |_: &[Type]| -> Result<Option<File>, Error> {
            Ok(Some(new_file("zero", "", &[]).into()))
        })],
    );
    assert_eq!(paths(&must_gen(&j, &groups()[..1])), ["zero"]);

    // all dropped means subtree does not run
    let called = AtomicBool::new(false);
    let j = gr().adapt(
        |_: &Group| -> Result<Vec<Type>, Error> { Ok(Vec::new()) },
        [ty().new("M", |_: &[Type]| -> Result<Option<File>, Error> {
            called.store(true, Ordering::Relaxed);
            Ok(None)
        })],
    );
    must_gen(&j, &groups());
    assert!(
        !called.load(Ordering::Relaxed),
        "subtree ran with zero inputs"
    );
}

/// Go: TestAdaptErrors.
#[test]
fn test_adapt_errors() {
    let boom = Error::new("bind failed");
    // The kind2pd case: the adapter itself fails.
    let j = gr().adapt(
        |g: &Group| -> Result<Type, Error> {
            if g.name == "g2" {
                return Err(boom.clone());
            }
            Ok(g.types[0].clone())
        },
        [ty().new("O2O", o2o)],
    );
    let err = j.generate(&groups()).unwrap_err();
    assert!(is(&err, &boom), "expected wrapped adapter error, got {err}");
    assert_eq!(
        err.to_string(),
        r#"adapter failed: bind failed for input "g2""#
    );

    // Errors from within the subtree carry both inner and outer input
    // names.
    let j = gr().adapt(
        |g: &Group| -> Result<Vec<Type>, Error> { Ok(g.types.clone()) },
        [
            ty().new("Fails", |t: &Type| -> Result<Option<File>, Error> {
                if t.name == "c" {
                    return Err(boom.clone());
                }
                Ok(None)
            }),
        ],
    );
    let err = j.generate(&groups()).unwrap_err();
    assert_eq!(
        err.to_string(),
        r#"Fails: bind failed for input "c" for input "g2""#
    );
}

/// Go: TestNestedAdapt.
#[test]
fn test_nested_adapt() {
    #[derive(Clone)]
    struct Field {
        name: String,
    }
    let fi = jenny::r#for::<Field>([]);

    let j = jenny::prefix(
        "out",
        [
            gr().new("GroupDoc", |g: &Group| -> Result<Option<File>, Error> {
                Ok(Some(new_file(format!("{}.md", g.name), "", &[]).into()))
            }),
            gr().adapt(
                |g: &Group| -> Result<Vec<Type>, Error> { Ok(g.types.clone()) },
                [
                    ty().new("TypeDoc", |t: &Type| -> Result<Option<File>, Error> {
                        Ok(Some(new_file(format!("{}.md", t.name), "", &[]).into()))
                    })
                    .prefix("types"),
                    ty().adapt(
                        |t: &Type| -> Result<Vec<Field>, Error> {
                            Ok(vec![
                                Field {
                                    name: format!("{}1", t.name),
                                },
                                Field {
                                    name: format!("{}2", t.name),
                                },
                            ])
                        },
                        [
                            fi.new("FieldDoc", |f: &Field| -> Result<Option<File>, Error> {
                                Ok(Some(new_file(format!("{}.md", f.name), "", &[]).into()))
                            }),
                        ],
                    )
                    .prefix("fields"),
                ],
            ),
        ],
    );

    let fl = must_gen(&j, &groups());
    let want = [
        "out/g1.md",
        "out/g2.md",
        // g1's subtree runs its jennies in order over [a, b], then g2's
        // over [c]
        "out/types/a.md",
        "out/types/b.md",
        "out/fields/a1.md",
        "out/fields/a2.md",
        "out/fields/b1.md",
        "out/fields/b2.md",
        "out/types/c.md",
        "out/fields/c1.md",
        "out/fields/c2.md",
    ];
    assert_eq!(paths(&fl), want);
    for f in fl.iter() {
        let want = match &f.path()[..5] {
            "out/g" => "GroupDoc",
            "out/t" => "TypeDoc",
            "out/f" => "FieldDoc",
            _ => "",
        };
        assert_eq!(f.from_string(), want, "{}: From", f.path());
    }
}

/// Go: Example_adapt.
#[test]
fn example_adapt() {
    let gr = jenny::r#for::<Group>([]);
    let ty = jenny::r#for::<Type>([]);

    let r#gen = pipeline([
        gr.new("GroupDocs", |g: &Group| -> Result<Option<File>, Error> {
            Ok(Some(
                new_file(format!("{}.md", g.name), format!("# {}", g.name), &[]).into(),
            ))
        })
        .prefix("docs"),
        gr.adapt(
            |g: &Group| -> Result<Vec<Type>, Error> { Ok(g.types.clone()) },
            [
                ty.new("GoTypes", |t: &Type| -> Result<Option<File>, Error> {
                    Ok(Some(
                        new_file(
                            format!("{}.go", t.name),
                            format!("type {} struct{{}}", t.name),
                            &[],
                        )
                        .into(),
                    ))
                })
                .prefix("go"),
            ],
        ),
    ]);

    let fs = r#gen.generate_fs(&groups()).unwrap();
    let mut out = String::new();
    for f in fs.as_files() {
        out += &format!("{} ({})\n", f.path(), f.from_string());
    }
    assert_eq!(
        out,
        "\
docs/g1.md (GroupDocs)
docs/g2.md (GroupDocs)
go/a.go (GoTypes)
go/b.go (GoTypes)
go/c.go (GoTypes)
"
    );
}
