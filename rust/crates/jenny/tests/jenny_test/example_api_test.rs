// Ported from github.com/sdboyer/jenny/example_api_test.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::MapFs;
use jenny::{
    Call, DriftError, Error, File, Files, Jenny, bytes_mapper, bytes_of, r#move, new_file, pipeline,
};

use crate::common::{TempDir, contents};

/// Go: printFiles.
fn print_files(out: &mut String, r: Result<Files, Error>) {
    let fl = match r {
        Ok(fl) => fl,
        Err(err) => {
            *out += &format!("error: {err}\n");
            return;
        }
    };
    for f in fl.iter() {
        let data = contents(std::slice::from_ref(f))[f.path()].clone();
        if data.is_empty() {
            *out += &format!("{} ({})\n", f.path(), f.from_string());
        } else {
            *out += &format!("{} ({}) {data}\n", f.path(), f.from_string());
        }
    }
}

fn strs(ss: &[&str]) -> Vec<String> {
    ss.iter().map(|s| (*s).to_owned()).collect()
}

/// New accepts a generator func of any of the four shapes. Single-input
/// funcs are called once per input; many-input funcs once with all of them.
/// Go: ExampleBuilder_New.
#[test]
fn example_builder_new() {
    let str = jenny::r#for::<String>([]);

    let per_input = str.new("PerInput", |s: &String| -> Result<Option<File>, Error> {
        Ok(Some(new_file(format!("{s}.txt"), s.as_str(), &[]).into()))
    });
    let index = str.new("Index", |ss: &[String]| -> Result<Option<File>, Error> {
        Ok(Some(new_file("index.txt", ss.join(","), &[]).into()))
    });

    let mut out = String::new();
    print_files(&mut out, per_input.generate(&strs(&["a", "b"])));
    print_files(&mut out, index.generate(&strs(&["a", "b"])));
    assert_eq!(
        out,
        "\
a.txt (PerInput) a
b.txt (PerInput) b
index.txt (Index) a,b
"
    );
}

/// InputName lets errors from single-input jennies say which input failed.
/// Go: ExampleInputName.
#[test]
fn example_input_name() {
    struct Kind {
        name: String,
    }
    let kind = jenny::r#for([jenny::input_name(|k: &Kind| k.name.clone())]);

    let j = kind.new("GoTypes", |k: &Kind| -> Result<Option<File>, Error> {
        if k.name == "playlist" {
            return Err(Error::new("unsupported field type"));
        }
        Ok(Some(new_file(format!("{}.go", k.name), "", &[]).into()))
    });

    let err = j
        .generate(&[
            Kind {
                name: "dashboard".to_owned(),
            },
            Kind {
                name: "playlist".to_owned(),
            },
        ])
        .unwrap_err();
    assert_eq!(
        format!("{err}\n"),
        "GoTypes: unsupported field type for input \"playlist\"\n"
    );
}

/// The adapter func's shape decides how the adapted pipeline runs. Here, a
/// single-input adapter runs the Type pipeline once per Group, so the
/// many-input "Index" jenny makes one index per group. Go:
/// ExampleBuilder_Adapt.
#[test]
fn example_builder_adapt() {
    // The example names its groups, and reads only their types, as Go's
    // does.
    #[allow(dead_code)]
    struct Group {
        name: String,
        types: Vec<String>,
    }
    let group = jenny::r#for::<Group>([]);
    let typ = jenny::r#for::<String>([]);

    let index = typ.new("Index", |ts: &[String]| -> Result<Option<File>, Error> {
        Ok(Some(
            new_file(format!("index-{}", ts[0]), ts.join(","), &[]).into(),
        ))
    });

    let per_group = group.adapt(
        |g: &Group| -> Result<Vec<String>, Error> { Ok(g.types.clone()) },
        [index.clone()],
    );
    let all_at_once = group.adapt(
        |gs: &[Group]| -> Result<Vec<String>, Error> {
            Ok(gs.iter().flat_map(|g| g.types.clone()).collect())
        },
        [index],
    );

    let groups = [
        Group {
            name: "core".to_owned(),
            types: strs(&["user", "team"]),
        },
        Group {
            name: "billing".to_owned(),
            types: strs(&["invoice"]),
        },
    ];
    let mut out = String::new();
    print_files(&mut out, per_group.generate(&groups));
    print_files(&mut out, all_at_once.generate(&groups));
    assert_eq!(
        out,
        "\
index-user (Index) user,team
index-invoice (Index) invoice
index-user (Index) user,team,invoice
"
    );
}

/// Pipeline runs jennies of the same input type over the same inputs. Their
/// files share one path namespace, so colliding paths are an error. Go:
/// ExamplePipeline.
#[test]
fn example_pipeline() {
    let str = jenny::r#for::<String>([]);
    let go_file = str.new("Go", |s: &String| -> Result<Option<File>, Error> {
        Ok(Some(new_file(format!("{s}.go"), "", &[]).into()))
    });
    let ts_file = str.new("TS", |s: &String| -> Result<Option<File>, Error> {
        Ok(Some(new_file(format!("{s}.ts"), "", &[]).into()))
    });

    let mut out = String::new();
    print_files(
        &mut out,
        pipeline([go_file.clone(), ts_file]).generate(&strs(&["user"])),
    );
    let err = pipeline([go_file.clone(), go_file]).generate(&strs(&["user"]));
    out += &format!("{}\n", err.is_err());
    assert_eq!(
        out,
        "\
user.go (Go)
user.ts (TS)
true
"
    );
}

/// Decorating methods apply left to right, in the order they read. Go:
/// ExampleJenny_Prefix.
#[test]
fn example_jenny_prefix() {
    let j = jenny::r#for::<String>([]).new("J", |s: &String| -> Result<Option<File>, Error> {
        Ok(Some(new_file(format!("{s}.go"), "", &[]).into()))
    });
    let mut out = String::new();
    print_files(
        &mut out,
        j.prefix("inner").prefix("outer").generate(&strs(&["user"])),
    );
    assert_eq!(out, "outer/inner/user.go (J)\n");
}

/// Go: ExampleJenny_Map.
#[test]
fn example_jenny_map() {
    let header = bytes_mapper(|f: &File, data: Vec<u8>| {
        let mut out =
            format!("// Code generated by {}. DO NOT EDIT.\n", f.from_string()).into_bytes();
        out.extend(data);
        Ok(out)
    });
    let j =
        jenny::r#for::<String>([]).new("GoTypes", |s: &String| -> Result<Option<File>, Error> {
            Ok(Some(
                new_file(format!("{s}.go"), format!("package {s}"), &[]).into(),
            ))
        });

    let fl = j.map(header).generate(&strs(&["user"])).unwrap();
    let data = bytes_of(&fl[0]).unwrap();
    assert_eq!(
        String::from_utf8_lossy(data),
        "\
// Code generated by GoTypes. DO NOT EDIT.
package user"
    );
}

/// With applies wrappers defined outside this crate, so they chain like
/// the built-in methods. Go: ExampleJenny_With.
#[test]
fn example_jenny_with() {
    // A reusable wrapper: route test files into a separate tree.
    let tests_apart = |j: Jenny<'static, String>| {
        j.map(|f: File| -> Result<File, Error> {
            if f.path().ends_with("_test.go") {
                let p = format!("tests/{}", f.path());
                return Ok(r#move(f, &p));
            }
            Ok(f)
        })
    };

    let j = jenny::r#for::<String>([]).new("Go", |s: &String| -> Result<Files, Error> {
        Ok(Files(vec![
            new_file(format!("{s}.go"), "", &[]).into(),
            new_file(format!("{s}_test.go"), "", &[]).into(),
        ]))
    });
    let mut out = String::new();
    print_files(
        &mut out,
        j.with([tests_apart])
            .prefix("gen")
            .generate(&strs(&["user"])),
    );
    assert_eq!(
        out,
        "\
gen/user.go (Go)
gen/tests/user_test.go (Go)
"
    );
}

/// The prefix function applies one prefix to a group of jennies. Go:
/// ExamplePrefix.
#[test]
fn example_prefix() {
    let str = jenny::r#for::<String>([]);
    let mut out = String::new();
    print_files(
        &mut out,
        jenny::prefix(
            "pkg/registry",
            [
                str.new("Registry", |_: &[String]| -> Result<Option<File>, Error> {
                    Ok(Some(new_file("registry.go", "", &[]).into()))
                }),
                str.new(
                    "RegistryTest",
                    |_: &[String]| -> Result<Option<File>, Error> {
                        Ok(Some(new_file("registry_test.go", "", &[]).into()))
                    },
                ),
            ],
        )
        .generate(&strs(&["a", "b"])),
    );
    assert_eq!(
        out,
        "\
pkg/registry/registry.go (Registry)
pkg/registry/registry_test.go (RegistryTest)
"
    );
}

/// GenerateWith tells an observer of each call a jenny makes, as it
/// returns. The observer sees each generator func's error as the func
/// returned it, before jenny labels it with the jenny and the input, and
/// each func's Files as the func made them, before Prefix places them. Go:
/// ExampleJenny_GenerateWith.
#[test]
fn example_jenny_generate_with() {
    let str = jenny::r#for([jenny::input_name(|s: &String| s.clone())]);
    let j = pipeline([
        str.new("Go", |s: &String| -> Result<Option<File>, Error> {
            if s.to_lowercase() != *s {
                return Err(Error::new("not lower case"));
            }
            Ok(Some(new_file(format!("{s}.go"), "", &[]).into()))
        }),
        str.new("Index", |_: &[String]| -> Result<Option<File>, Error> {
            Ok(Some(new_file("index.go", "", &[]).into()))
        }),
    ])
    .prefix("gen");

    let mut out = String::new();
    let log_call = |c: Call<'_>| {
        // Go prints the inputs, which are strings, as a slice.
        let ins: Vec<&str> = c
            .r#in
            .iter()
            .map(|v| v.downcast_ref::<String>().expect("a String input").as_str())
            .collect();
        out += &format!("{} {} [{}]", c.kind, c.name, ins.join(" "));
        for f in c.files.iter() {
            out += &format!(" {}", f.path());
        }
        if let Some(err) = &c.err {
            out += &format!(" error: {err}");
        }
        out += "\n";
    };
    let err = j
        .generate_with(log_call, &strs(&["user", "Team"]))
        .unwrap_err();
    out += &format!("returned: {err}\n");
    assert_eq!(
        out,
        "\
generator Go [user] user.go
generator Go [Team] error: not lower case
generator Index [user Team] index.go
returned: Go: not lower case for input \"Team\"
"
    );
}

/// The usual generator main: write files, or in CI, verify that the files
/// on disk are up to date. Go: ExampleFS_Verify.
#[test]
fn example_fs_verify() {
    let j = jenny::r#for::<String>([]).new("Go", |s: &String| -> Result<Option<File>, Error> {
        Ok(Some(
            new_file(format!("{s}.go"), format!("package {s}\n"), &[]).into(),
        ))
    });
    let fs = j.generate_fs(&strs(&["user", "team"])).unwrap();

    // Go: os.MkdirTemp, and os.RemoveAll when done.
    let root = TempDir::new();

    let _ = fs.write(root.path());
    let mut out = format!(
        "after Write: {}\n",
        match fs.verify(root.path()) {
            Ok(()) => "<nil>".to_owned(),
            Err(err) => err.to_string(),
        }
    );

    let _ = std::fs::write(root.join("team.go"), b"package edited\n");
    let err = fs.verify(root.path()).unwrap_err().to_string();
    // The error goes on to include a diff of the file's contents.
    let first_line = err.split('\n').next().unwrap();
    out += &format!("after edit: {first_line}\n");
    assert_eq!(
        out,
        "\
after Write: <nil>
after edit: team.go would have changed:
"
    );
}

/// VerifyFS checks against any Fs, here a map standing in for a goldens
/// archive. Each file that drifted is a DriftError. Go: ExampleFS_VerifyFS.
#[test]
fn example_fs_verify_fs() {
    let j = jenny::r#for::<String>([]).new("Go", |s: &String| -> Result<Option<File>, Error> {
        Ok(Some(
            new_file(format!("gen/{s}.go"), format!("package {s}\n"), &[]).into(),
        ))
    });
    let fs = j.generate_fs(&strs(&["user", "team"])).unwrap();

    let goldens: MapFs = [("gen/user.go".to_owned(), b"package user\n".to_vec())]
        .into_iter()
        .collect();
    let err = fs.verify_fs(&goldens).unwrap_err();
    let mut out = String::new();
    if let Some(drift) = err.find::<DriftError>() {
        out += &format!("{} missing: {}\n", drift.path, drift.missing);
    }
    assert_eq!(out, "gen/team.go missing: true\n");
}
