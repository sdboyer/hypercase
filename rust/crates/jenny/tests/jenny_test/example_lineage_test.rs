// Ported from github.com/sdboyer/jenny/example_lineage_test.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's goSpec formats its Go source with go/format, and goPackageFromDir
// parses and reprints each Go file with go/parser and go/format, none of
// which has a Rust counterpart. format_source stands in for go/format, and
// goPackageFromDir rewrites the package clause of the source as bytes. The
// outputs are Go's.

use jenny::fs::{base, dir, ext};
use jenny::{Error, File, FileMapper, Files, bytes_mapper, bytes_of, new_file};

use crate::common::{must_gen, quote};
use crate::readme_test::{format_source, title};

/// Lineage and Schema stand in for a lineage, which holds several versions
/// of a schema.
#[derive(Clone)]
pub(crate) struct Lineage {
    pub(crate) name: String,
    schemas: Vec<Schema>,
}

#[derive(Clone)]
pub(crate) struct Schema {
    major: i64,
    minor: i64,
    fields: Vec<String>,
}

pub(crate) fn lineages() -> Vec<Lineage> {
    vec![Lineage {
        name: "playlist".to_owned(),
        schemas: vec![
            Schema {
                major: 0,
                minor: 0,
                fields: vec!["name".to_owned()],
            },
            Schema {
                major: 1,
                minor: 0,
                fields: vec!["name".to_owned(), "interval".to_owned()],
            },
        ],
    }]
}

pub(crate) fn schemas_of(l: &Lineage) -> Result<Vec<Schema>, Error> {
    Ok(l.schemas.clone())
}

pub(crate) fn version_dir(s: &Schema) -> String {
    format!("v{}_{}", s.major, s.minor)
}

/// goSpec is the Go source for one schema, in package pkg. Both lineage
/// examples share it, as jennies share logic through plain helpers.
fn go_spec(pkg: &str, s: &Schema) -> Result<Vec<u8>, Error> {
    let mut b = format!("package {pkg}\n\ntype Spec struct {{\n");
    for f in &s.fields {
        b += &format!("\t{} string\n", title(f));
    }
    b += "}\n";
    format_source(b.as_bytes())
}

/// schemaGoTypes generates Go types for one schema. It knows nothing about
/// lineages: it writes types.go in package schema, so it's also usable on
/// its own over a single schema.
pub(crate) fn schema_go_types(s: &Schema) -> Result<Option<File>, Error> {
    let src = go_spec("schema", s)?;
    Ok(Some(new_file("types.go", src, &[]).into()))
}

/// Go: go/token.IsIdentifier.
fn is_identifier(name: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "break",
        "case",
        "chan",
        "const",
        "continue",
        "default",
        "defer",
        "else",
        "fallthrough",
        "for",
        "func",
        "go",
        "goto",
        "if",
        "import",
        "interface",
        "map",
        "package",
        "range",
        "return",
        "select",
        "struct",
        "switch",
        "type",
        "var",
    ];
    if name.is_empty() || KEYWORDS.contains(&name) {
        return false;
    }
    name.chars()
        .enumerate()
        .all(|(i, c)| c.is_alphabetic() || c == '_' || (i != 0 && c.is_numeric()))
}

/// goPackageFromDir sets each Go file's package clause to the name of the
/// directory the file is in. Package names are Go's business, not jenny's,
/// so this is a plain FileMapper. It needs no input, only the File's path,
/// so it works wherever it's applied outside the placement it follows.
/// Applied before the file has a directory, it fails rather than guessing.
pub(crate) fn go_package_from_dir() -> FileMapper<'static> {
    bytes_mapper(|f: &File, data: Vec<u8>| {
        if ext(f.path()) != ".go" {
            return Ok(data);
        }
        let dir = dir(f.path());
        let pkg = base(&dir);
        if !is_identifier(pkg) {
            return Err(Error::new(format!(
                "directory {} is not a Go package name",
                quote(pkg)
            )));
        }
        // Go: parse the file, set its package name, and print it.
        let text = String::from_utf8_lossy(&data);
        let mut out = String::new();
        let mut done = false;
        for line in text.split_inclusive('\n') {
            if !done && line.starts_with("package ") {
                out += &format!("package {pkg}\n");
                done = true;
            } else {
                out += line;
            }
        }
        Ok(out.into_bytes())
    })
}

fn print_lineage_files(out: &mut String, r: Result<Files, Error>) {
    let fl = match r {
        Ok(fl) => fl,
        Err(err) => {
            *out += &format!("{err}\n");
            return;
        }
    };
    for f in fl.iter() {
        match f.render() {
            Ok(data) => {
                *out += &format!(
                    "== {} ({})\n{}",
                    f.path(),
                    f.from_string(),
                    String::from_utf8_lossy(&data)
                )
            }
            Err(err) => {
                *out += &format!("{err}\n");
                return;
            }
        }
    }
}

/// The lineage jenny wraps the schema jenny, and only places its output.
/// PrefixBy puts each schema's files in a directory named for its version,
/// and goPackageFromDir names the Go package after that directory. The
/// outer PrefixBy sees lineages and the inner one sees schemas, because
/// each sees the inputs it's given. Go: Example_lineagePrefixBy.
#[test]
fn example_lineage_prefix_by() {
    let lin = jenny::r#for([jenny::input_name(|l: &Lineage| l.name.clone())]);
    let sch = jenny::r#for([jenny::input_name(version_dir)]);

    let r#gen = lin
        .prefix_by(
            |l: &Lineage| l.name.clone(),
            [lin.adapt(
                schemas_of,
                [sch.prefix_by(version_dir, [sch.new("GoTypes", schema_go_types)])],
            )],
        )
        .map(go_package_from_dir());

    let mut out = String::new();
    print_lineage_files(&mut out, r#gen.generate(&lineages()));

    // The schema jenny, run on its own, is unchanged.
    print_lineage_files(
        &mut out,
        sch.new("GoTypes", schema_go_types)
            .generate(&lineages()[0].schemas[..1]),
    );
    assert_eq!(
        out,
        "\
== playlist/v0_0/types.go (GoTypes)
package v0_0

type Spec struct {
\tName string
}
== playlist/v1_0/types.go (GoTypes)
package v1_0

type Spec struct {
\tName     string
\tInterval string
}
== types.go (GoTypes)
package schema

type Spec struct {
\tName string
}
"
    );
}

/// placedSchema is a Schema with the directory its output goes in and the
/// Go package it's in.
#[derive(Clone)]
pub(crate) struct PlacedSchema {
    schema: Schema,
    pub(crate) dir: String,
    pkg: String,
}

pub(crate) fn place_schemas(l: &Lineage) -> Result<Vec<PlacedSchema>, Error> {
    Ok(l.schemas
        .iter()
        .map(|s| {
            let v = version_dir(s);
            PlacedSchema {
                schema: s.clone(),
                dir: format!("{}/{v}", l.name),
                pkg: v,
            }
        })
        .collect())
}

/// placedGoTypes generates Go types for a placed schema, and writes its own
/// path and package from the placement.
pub(crate) fn placed_go_types(p: &PlacedSchema) -> Result<Option<File>, Error> {
    let src = go_spec(&p.pkg, &p.schema)?;
    Ok(Some(
        new_file(format!("{}/types.go", p.dir), src, &[]).into(),
    ))
}

/// The alternative to Example_lineagePrefixBy: the adapter decides the
/// layout, as data, and the schema jenny writes its own path and package
/// from it. The output is the same. Go: Example_lineageAdapt.
#[test]
fn example_lineage_adapt() {
    let lin = jenny::r#for([jenny::input_name(|l: &Lineage| l.name.clone())]);
    let placed = jenny::r#for([jenny::input_name(|p: &PlacedSchema| p.dir.clone())]);

    let r#gen = lin.adapt(place_schemas, [placed.new("GoTypes", placed_go_types)]);

    let mut out = String::new();
    print_lineage_files(&mut out, r#gen.generate(&lineages()));
    assert_eq!(
        out,
        "\
== playlist/v0_0/types.go (GoTypes)
package v0_0

type Spec struct {
\tName string
}
== playlist/v1_0/types.go (GoTypes)
package v1_0

type Spec struct {
\tName     string
\tInterval string
}
"
    );
}

/// goPackageFromDir names the package from wherever the file ends up, so
/// it can sit outside any later Prefix, and fails if it runs before the
/// file is placed. Go: TestGoPackageFromDir.
#[test]
fn test_go_package_from_dir() {
    let sch = jenny::r#for([jenny::input_name(version_dir)]);
    let r#gen = sch.new("GoTypes", schema_go_types);
    let s = lineages()[0].schemas[1].clone();
    let s = std::slice::from_ref(&s);

    let outer = sch
        .prefix_by(version_dir, [r#gen.clone()])
        .map(go_package_from_dir())
        .prefix("pkg/playlist");
    let fl = must_gen(&outer, s);
    assert_eq!(fl[0].path(), "pkg/playlist/v1_0/types.go");
    let data = bytes_of(&fl[0]).unwrap();
    assert!(
        data.starts_with(b"package v1_0\n"),
        "package clause not rewritten:\n{}",
        String::from_utf8_lossy(data)
    );

    let err = sch
        .prefix_by(version_dir, [r#gen.clone().map(go_package_from_dir())])
        .generate(s);
    assert!(
        matches!(&err, Err(err) if err.to_string().contains(r#"directory "." is not a Go package name"#)),
        "expected an error for a file with no directory, got {:?}",
        err.map(|_| ())
    );
    let err = sch
        .prefix_by(|_: &Schema| "v1.0".to_owned(), [r#gen])
        .map(go_package_from_dir())
        .generate(s);
    assert!(
        matches!(&err, Err(err) if err.to_string().contains(r#"directory "v1.0" is not a Go package name"#)),
        "expected an error for a directory that isn't a Go identifier, got {:?}",
        err.map(|_| ())
    );
}
