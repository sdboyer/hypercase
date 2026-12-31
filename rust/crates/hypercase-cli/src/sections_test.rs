// Ported from github.com/sdboyer/hypercase/cmd/hypercase/sections_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// As in main_test.rs, the fixture is a Cargo workspace where Go's is a Go
// module, and its registries record Rust's test file patterns. Its
// languages are Go's, so that what sections writes is what
// testdata/sections.json records.

use std::collections::BTreeMap;

use hypercase::archive::Section;
use hypercase::internal::conflict;
use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::registry::{
    self, Flaw, INPUTS_NONE, Output as Declared, Path, Perturbation, Registry, Suite, Type,
    TypeName, Update,
};
use hypercase::internal::root::top_dir;
use hypercase::internal::{base64, diff, subtree};
use hypercase::root;
use hypercase::snapshot;
use hypercase::toolchain::{LANG, MANIFEST, TEST_COMMAND};
use jenny::fs;

use crate::main_test::{
    WORKSPACE_MANIFEST, cases, dir_at, golden, hypercase, m_sheet, m_update, ok, reg_in, reg_path,
    stale_why, type_name, with_tests, write,
};
use crate::usage_test::usage_of;

/// The archive of the sections fixture, as a person writes it. Go:
/// sectionsArchive.
const SECTIONS_ARCHIVE: &str = "A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- gaps --
evaluate/go Names each cell of the cycle once. Waits on sheets#7.
variant/* evaluate/go Names each cell of the cycle once. Waits on sheets#7.
perturbation/looped/go evaluate/go Names the cell that refers to itself. Waits on sheets#8.
-- variant/extra/about --
C1 is a number no formula refers to, so the cycle is the same.
-- variant/extra/in/sheet/C1 --
4
";

/// The base's error.txt in Rust, a member of the packed file in r's harness
/// directory, with a byte that isn't UTF-8, which [`write`] can't take.
const RUST_ERROR: &[u8] = b"cycle: A1 \xff B1\n";

/// The sections fixture: a workspace at the top of its repository, whose
/// corpus root is its root, with the archive loop of the corpus sheet, as a
/// person writes it, and the members of its packed files, as the updates
/// of the Go root package and of the Rust package r write them: the cases
/// of evaluate in each language, a hand-written variant's, extra, the
/// variant of the perturbation looped, and the decline of the perturbation
/// emptied. The base's Go error.txt has no final newline, and looped's has
/// a line shaped like a txtar marker, none of which txtar can carry. The
/// base's Rust error.txt, [`RUST_ERROR`], [`write_sections`] writes.
/// Go: sectionsFiles.
fn sections_files() -> BTreeMap<String, String> {
    let rust_type = type_name("corpus::Sheet", "corpus::Sheet");
    const SHEET_DESC: &str =
        "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula.";
    let evaluate = |typ: TypeName| Suite {
        name: "evaluate".to_owned(),
        description: "Evaluates every cell of the sheet.".to_owned(),
        consumes: typ,
        corpora: vec!["sheet".to_owned()],
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            ..Path::default()
        }],
        probe: Some(false),
        outputs: vec![Declared {
            pattern: "error.txt".to_owned(),
            description: "The cells of the cycle the sheet has, if any.".to_owned(),
            inputs: INPUTS_NONE.to_owned(),
        }],
        ..Suite::default()
    };
    let go_reg = Registry {
        update: m_update(),
        root_package: true,
        flaws: vec![Flaw {
            name: "circular".to_owned(),
            description: "A loop.".to_owned(),
        }],
        types: vec![Type {
            dir: "sheet".to_owned(),
            description: SHEET_DESC.to_owned(),
            r#type: m_sheet(),
            perturbations: vec![
                Perturbation {
                    name: "emptied".to_owned(),
                    description: "Removes every formula but A1's.".to_owned(),
                    owned: true,
                    ..Perturbation::default()
                },
                Perturbation {
                    name: "looped".to_owned(),
                    description: "Makes A1 refer to itself, and removes B1.".to_owned(),
                    gives: vec!["circular".to_owned()],
                    owned: true,
                    ..Perturbation::default()
                },
            ],
        }],
        suites: vec![evaluate(m_sheet())],
        ..Registry::default()
    };
    let rust_reg = Registry {
        update: Update {
            dir: top_dir(),
            command: format!("M_UPDATE_GOLDEN=1 {}", TEST_COMMAND.rust),
        },
        root_package: true,
        types: vec![Type {
            dir: "sheet".to_owned(),
            description: SHEET_DESC.to_owned(),
            r#type: rust_type.clone(),
            ..Type::default()
        }],
        suites: vec![evaluate(rust_type)],
        ..Registry::default()
    };
    let go_file = format!(
        "{}/sheet/loop.hypercase/",
        registry::dir_of(LANG.go, &dir_at("."))
    );
    let rust_file = format!(
        "{}/sheet/loop.hypercase/",
        registry::dir_of(LANG.rust, &dir_at("r"))
    );
    let mut files: BTreeMap<String, String> = [
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (reg_path("."), reg_in(".", &go_reg)),
        (
            registry::path_of(LANG.rust, &dir_at("r")),
            reg_in(".", &rust_reg),
        ),
        (
            "testdata/sheet/loop.txtar".to_owned(),
            SECTIONS_ARCHIVE.to_owned(),
        ),
    ]
    .into_iter()
    .collect();
    for (name, data) in [
        ("out/evaluate/outcome", "failed\n"),
        (
            "out/evaluate/failure",
            "evaluate failed: cycle: A1 -> B1 -> A1\n",
        ),
        ("out/evaluate/error.txt", "cycle: A1 -> B1 -> A1"),
        ("variant/extra/out/evaluate/outcome", "failed\n"),
        (
            "variant/extra/out/evaluate/failure",
            "evaluate failed: cycle: A1 -> B1 -> A1\n",
        ),
        ("perturbation/looped/in/sheet/A1", "=A1\n"),
        ("perturbation/looped/delete", "sheet/B1\n"),
        ("perturbation/looped/out/evaluate/outcome", "failed\n"),
        (
            "perturbation/looped/out/evaluate/error.txt",
            "cycle: A1 -> A1\n-- sheet/A1 --\n=A1\n",
        ),
        (
            "perturbation/emptied/declined",
            "the base states circular, which emptied neither gives nor keeps\n",
        ),
    ] {
        files.insert(format!("{go_file}{name}"), data.to_owned());
    }
    files.insert(
        format!("{rust_file}out/evaluate/outcome"),
        "failed\n".to_owned(),
    );
    with_tests(&mut files, ".");
    with_tests(&mut files, "r");
    files
}

/// Writes `files`, as [`write`] does, then the base's Rust error.txt,
/// [`RUST_ERROR`], where `files` has the Rust packed file's other members.
fn write_sections(g: &Repo, files: &BTreeMap<String, String>) {
    write(g, files);
    let rust_file = format!(
        "{}/sheet/loop.hypercase",
        registry::dir_of(LANG.rust, &dir_at("r"))
    );
    if files.contains_key(&format!("{rust_file}/out/evaluate/outcome")) {
        subtree::rewrite(&fs::join(&[g.dir.as_str(), &rust_file]), |m| {
            m.insert("out/evaluate/error.txt".to_owned(), RUST_ERROR.to_vec());
        })
        .unwrap_or_else(|err| panic!("{err}"));
    }
}

/// Go: TestSections. sections --json writes the archive's comment and
/// every section of the archive merged with its packed files, in the
/// merged archive's order, each section's bytes as text where they are
/// UTF-8 and in base64, which base64 true records, where they aren't, as
/// the golden records, and the JSON reads back as the comment and the
/// sections snapshot::read_merged reads, byte for byte. A comment that
/// isn't UTF-8 it writes in base64, which commentBase64 true records.
/// Without --json, it writes the sections' names, a line each. Run in the
/// archive's directory, with the archive's path from there, it writes the
/// same.
#[test]
fn test_sections() {
    let g = Repo::new();
    write_sections(&g, &sections_files());
    let out = ok(&g, "", &["sections", "--json", "testdata/sheet/loop.txtar"]);
    golden("sections.json", &out);

    let got: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|err| panic!("{err}"));
    let mut read = Vec::new();
    for s in got["sections"].as_array().expect("an array of sections") {
        let o = s.as_object().expect("a section is an object");
        let name = o["name"].as_str().expect("a section's name").to_owned();
        let data = o["data"].as_str().expect("a section's data");
        let b64 = o.get("base64").and_then(serde_json::Value::as_bool) == Some(true);
        assert!(
            o.len() == 2 || o.len() == 3 && b64,
            "the section {name} is {o:?}, and has its name, its data and, where the data is base64, base64 true, alone"
        );
        let data = if b64 {
            base64::decode(data).expect("base64")
        } else {
            data.as_bytes().to_vec()
        };
        read.push(Section { name, data });
    }
    let c = root::find(&g.dir, ".").unwrap_or_else(|err| panic!("{err}"));
    let a = snapshot::read_merged(
        &c,
        &fs::join(&[g.dir.as_str(), "testdata/sheet/loop.txtar"]),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let (got_sections, want) = (quoted(&read), quoted(&a.archive().sections));
    assert!(
        got_sections == want,
        "the JSON reads back as:\n{got_sections}\nand snapshot::read_merged reads:\n{want}"
    );
    let comment = std::str::from_utf8(&a.archive().comment).expect("the comment is UTF-8");
    assert!(
        got["comment"].as_str() == Some(comment) && got.get("commentBase64").is_none(),
        "the JSON's comment is {:?}, base64 {:?}, and snapshot::read_merged reads the comment {comment:?}",
        got["comment"],
        got.get("commentBase64")
    );
    for name in [
        "out/evaluate/go/error.txt",
        "out/evaluate/rust/error.txt",
        "perturbation/looped/go/out/evaluate/go/error.txt",
        "perturbation/emptied/go/declined",
    ] {
        assert!(
            a.archive().section(name).is_some(),
            "the merged archive has no section {name}"
        );
    }

    let names: String = a
        .archive()
        .sections
        .iter()
        .map(|s| format!("{}\n", s.name))
        .collect();
    let got = ok(&g, "", &["sections", "testdata/sheet/loop.txtar"]);
    assert!(
        got == names,
        "sections without --json writes (-want +got):\n{}",
        diff::lines(names.as_bytes(), got.as_bytes())
    );
    let got = ok(&g, "testdata/sheet", &["sections", "--json", "loop.txtar"]);
    assert!(
        got == out,
        "sections run in the archive's directory writes (-want +got):\n{}",
        diff::lines(out.as_bytes(), got.as_bytes())
    );

    const COMMENT: &[u8] = b"A1 and B1 refer to each other \xff.\n";
    let (_, rest) = SECTIONS_ARCHIVE.split_once('\n').expect("a comment line");
    std::fs::write(
        fs::join(&[g.dir.as_str(), "testdata/sheet/loop.txtar"]),
        [COMMENT, rest.as_bytes()].concat(),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let got: serde_json::Value = serde_json::from_str(&ok(
        &g,
        "",
        &["sections", "--json", "testdata/sheet/loop.txtar"],
    ))
    .unwrap_or_else(|err| panic!("{err}"));
    let want = base64::encode(COMMENT);
    assert!(
        got["comment"].as_str() == Some(want.as_str())
            && got["commentBase64"].as_bool() == Some(true),
        "of a comment that isn't UTF-8, the JSON's comment is {:?}, base64 {:?}, want {want:?}, base64 true",
        got["comment"],
        got.get("commentBase64")
    );
}

/// Go: TestSectionsRustAlone. sections reads an archive of a repository
/// with no Cargo.toml, whose registries are Go's alone, as a Go project's
/// are: it writes the archive's sections merged with the Go package's
/// members.
#[test]
fn test_sections_go_alone() {
    let g = Repo::new();
    let mut files = sections_files();
    files.retain(|p, _| {
        p != MANIFEST.rust
            && !p.starts_with("r/")
            && !p.starts_with(&format!("{}/", registry::dir_of(LANG.rust, &dir_at("r"))))
    });
    write_sections(&g, &files);
    const WANT: &str = "in/sheet/A1\nin/sheet/B1\nflaws\ngaps\nout/evaluate/go/error.txt\nout/evaluate/go/failure\nout/evaluate/go/outcome\nvariant/extra/about\nvariant/extra/in/sheet/C1\nvariant/extra/out/evaluate/go/failure\nvariant/extra/out/evaluate/go/outcome\nperturbation/emptied/go/declined\nperturbation/looped/go/in/sheet/A1\nperturbation/looped/go/delete\nperturbation/looped/go/out/evaluate/go/error.txt\nperturbation/looped/go/out/evaluate/go/outcome\n";
    let got = ok(&g, "", &["sections", "testdata/sheet/loop.txtar"]);
    assert!(
        got == WANT,
        "sections writes (-want +got):\n{}",
        diff::lines(WANT.as_bytes(), got.as_bytes())
    );
}

/// Go: TestSectionsRefuses. sections exits 2 for a usage error, and 1,
/// writing nothing on stdout, where it reads no merged archive, with the
/// message snapshot::read_merged gives, each path named from the current
/// directory and the corpus root by its path from the repository's top,
/// wherever sections runs: a path that is no archive of a corpus root, a
/// registry the run refuses, a packed file with git's conflict markers, a
/// member no update writes, a corpus no registry declares, read from the
/// corpus root and from below it, a corpus root in no git repository, which
/// it names by its path on disk, and one no registry names, where it leaves
/// no lock file; an archive or a corpus's directory that is a symbolic
/// link, and a directory in the archive's place, in the run's words; and a
/// corpus root that isn't the workspace's whose `testdata/` is a symbolic
/// link, dangling or not, in the run's words, where it leaves no lock file
/// where the link links to, and one with no `testdata/`, which has no
/// archive to read.
#[test]
fn test_sections_refuses() {
    const USAGE: &str = "usage: hypercase sections [--json] <archive>\n";
    let cobra_usage = usage_of(&["sections"]);
    let rust_file = format!(
        "{}/sheet/loop.hypercase",
        registry::dir_of(LANG.rust, &dir_at("r"))
    );
    // A corpus root that isn't the workspace's, with its registry, and its
    // archive in other.real/, where its testdata/ links to.
    let other = || {
        let reg = Registry {
            update: m_update(),
            root_package: true,
            types: vec![Type {
                dir: "sheet".to_owned(),
                description: "A spreadsheet.".to_owned(),
                r#type: type_name("other::Sheet", "other::Sheet"),
                ..Type::default()
            }],
            ..Registry::default()
        };
        let mut files = BTreeMap::from([
            (reg_path("other"), reg_in("other", &reg)),
            (
                "other.real/sheet/loop.txtar".to_owned(),
                SECTIONS_ARCHIVE.to_owned(),
            ),
        ]);
        with_tests(&mut files, "other");
        files.into_iter().collect::<Vec<_>>()
    };
    const LINKED_TESTDATA: &str = "hypercase sections: other/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything.\n";
    struct Case {
        name: &'static str,
        /// Added to the fixture's files.
        files: Vec<(String, String)>,
        /// The prefix of the fixture's files left out.
        drop: String,
        /// The repository's .git removed.
        no_git: bool,
        /// Changes the repository, at the directory given, before the
        /// command runs.
        setup: Option<fn(&str)>,
        /// A lock file, relative to the repository, that the refusal leaves
        /// missing.
        no_lock: &'static str,
        dir: &'static str,
        args: &'static [&'static str],
        code: i32,
        want: String,
    }
    let usage = |name, args, want: &str| Case {
        name,
        files: Vec::new(),
        drop: String::new(),
        no_git: false,
        setup: None,
        no_lock: "",
        dir: "",
        args,
        code: 2,
        want: format!("{want}\n{USAGE}"),
    };
    let table = vec![
        usage("no archive", &["sections"], "hypercase sections takes one archive, and was given 0."),
        usage("two archives", &["sections", "a.txtar", "b.txtar"], "hypercase sections takes one archive, and was given 2."),
        usage("an empty path", &["sections", ""], "hypercase sections: the archive's path is empty."),
        Case {
            want: format!("hypercase sections: --json is given twice, and each flag may be given once\n{cobra_usage}"),
            ..usage("json twice", &["sections", "--json", "--json", "x.txtar"], "")
        },
        Case {
            code: 1,
            want: "hypercase sections: loop.txtar: it is not under the corpus root's testdata/, where a corpus's archives are, so no run reads it as an input.\nName an archive of the corpus root, testdata/<corpus>/<archive>.txtar under it.\n".to_owned(),
            ..usage("no archive's path", &["sections", "loop.txtar"], "")
        },
        Case {
            files: vec![(reg_path("gone"), reg_in(".", &Registry { update: m_update(), ..Registry::default() }))],
            dir: "testdata/sheet",
            code: 1,
            want: format!("hypercase sections: ../hypercase/go/gone/registry.json is a registry, and {}.\nDelete its harness directory, ../hypercase/go/gone/, or restore its package's tests.\n", stale_why()),
            ..usage("a stale registry", &["sections", "loop.txtar"], "")
        },
        Case {
            files: vec![(rust_file.clone(), "== out/evaluate/outcome 7 ==\n<<<<<<< HEAD\nfailed\n=======\npassed\n>>>>>>> main\n\n".to_owned())],
            drop: format!("{rust_file}/"),
            code: 1,
            want: format!("hypercase sections: reading the files of testdata/sheet/loop.txtar in the harness directories: testdata/hypercase/rust/r/sheet/loop.hypercase has git's conflict markers at byte 29. {}\n", conflict::PROCEDURE),
            ..usage("a packed file with git's conflict markers", &["sections", "testdata/sheet/loop.txtar"], "")
        },
        Case {
            files: vec![("testdata/notes/loop.txtar".to_owned(), SECTIONS_ARCHIVE.to_owned())],
            code: 1,
            want: "hypercase sections: no registry of the corpus root . declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of testdata/notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.\n".to_owned(),
            ..usage("a corpus no registry declares", &["sections", "testdata/notes/loop.txtar"], "")
        },
        Case {
            files: vec![("testdata/notes/loop.txtar".to_owned(), SECTIONS_ARCHIVE.to_owned())],
            dir: "testdata/sheet",
            code: 1,
            want: "hypercase sections: no registry of the corpus root . declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of ../notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.\n".to_owned(),
            ..usage("a corpus no registry declares, read from below the corpus root", &["sections", "../notes/loop.txtar"], "")
        },
        Case {
            files: vec![(format!("{}/sheet/loop.hypercase/out/format/outcome", registry::dir_of(LANG.go, &dir_at("."))), "passed\n".to_owned())],
            dir: "testdata/sheet",
            code: 1,
            want: "hypercase sections: ../hypercase/go/_top/sheet/loop.hypercase/out/format/outcome is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.\n".to_owned(),
            ..usage("a member no update writes", &["sections", "loop.txtar"], "")
        },
        Case {
            files: vec![("other/testdata/sheet/loop.txtar".to_owned(), SECTIONS_ARCHIVE.to_owned())],
            code: 1,
            no_lock: "other/testdata/.hypercase.lock",
            want: "hypercase sections: no registry names the corpus root other as its corpus root, so no update writes the files of other/testdata/sheet/loop.txtar.\nRun the update of each package whose tests read the archive: it writes the package's registry, then the archive's files.\n".to_owned(),
            ..usage("a corpus root no registry names", &["sections", "other/testdata/sheet/loop.txtar"], "")
        },
        Case {
            setup: Some(|dir| {
                std::fs::rename(fs::join(&[dir, "testdata/sheet/loop.txtar"]), fs::join(&[dir, "loop.real"])).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink("../../loop.real", fs::join(&[dir, "testdata/sheet/loop.txtar"])).unwrap_or_else(|err| panic!("{err}"));
            }),
            code: 1,
            want: "hypercase sections: testdata/ holds no symbolic links: testdata/sheet/loop.txtar is one.\nRemove it, or replace it with a copy of what it names, if it names anything.\n".to_owned(),
            ..usage("an archive that is a symbolic link", &["sections", "testdata/sheet/loop.txtar"], "")
        },
        Case {
            setup: Some(|dir| {
                std::fs::rename(fs::join(&[dir, "testdata/sheet"]), fs::join(&[dir, "sheet.real"])).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink("../sheet.real", fs::join(&[dir, "testdata/sheet"])).unwrap_or_else(|err| panic!("{err}"));
            }),
            code: 1,
            want: "hypercase sections: testdata/ holds no symbolic links: testdata/sheet is one.\nRemove it, or replace it with a copy of what it names, if it names anything.\n".to_owned(),
            ..usage("a corpus's directory that is a symbolic link", &["sections", "testdata/sheet/loop.txtar"], "")
        },
        Case {
            setup: Some(|dir| {
                let p = fs::join(&[dir, "testdata/sheet/loop.txtar"]);
                std::fs::remove_file(&p).unwrap_or_else(|err| panic!("{err}"));
                std::fs::create_dir(&p).unwrap_or_else(|err| panic!("{err}"));
            }),
            code: 1,
            want: "hypercase sections: testdata/sheet/loop.txtar is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it.\n".to_owned(),
            ..usage("a directory in the archive's place", &["sections", "testdata/sheet/loop.txtar"], "")
        },
        Case {
            files: other(),
            setup: Some(|dir| std::os::unix::fs::symlink("../other.real", fs::join(&[dir, "other/testdata"])).unwrap_or_else(|err| panic!("{err}"))),
            code: 1,
            no_lock: "other.real/.hypercase.lock",
            want: LINKED_TESTDATA.to_owned(),
            ..usage("a corpus root whose testdata/ is a symbolic link", &["sections", "other/testdata/sheet/loop.txtar"], "")
        },
        Case {
            files: other(),
            setup: Some(|dir| std::os::unix::fs::symlink("../other.gone", fs::join(&[dir, "other/testdata"])).unwrap_or_else(|err| panic!("{err}"))),
            code: 1,
            no_lock: "other.gone/.hypercase.lock",
            want: LINKED_TESTDATA.to_owned(),
            ..usage("a corpus root whose testdata/ is a dangling symbolic link", &["sections", "other/testdata/sheet/loop.txtar"], "")
        },
        Case {
            files: other(),
            code: 1,
            no_lock: "other/testdata/.hypercase.lock",
            want: "hypercase sections: reading other/testdata/sheet/loop.txtar: no such file or directory.\nName an archive that exists, and that can be read.\n".to_owned(),
            ..usage("a corpus root with no testdata/", &["sections", "other/testdata/sheet/loop.txtar"], "")
        },
        Case {
            no_git: true,
            dir: "testdata/sheet",
            code: 1,
            want: "hypercase sections: the corpus root $DIR has no registry: no directory, from $DIR upward, has a .git, so it is in no git repository, and a repository's registries are at its top, so no update writes the files of loop.txtar.\nRead the archive in a git checkout of its repository.\n".to_owned(),
            ..usage("a corpus root in no git repository", &["sections", "loop.txtar"], "")
        },
    ];
    cases(table.into_iter().map(|tt| {
        let name = tt.name.to_owned();
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            let mut files = sections_files();
            if !tt.drop.is_empty() {
                files.retain(|p, _| !p.starts_with(&tt.drop));
            }
            files.extend(tt.files);
            write_sections(&g, &files);
            if tt.no_git {
                std::fs::remove_dir_all(fs::join(&[g.dir.as_str(), ".git"]))
                    .unwrap_or_else(|err| panic!("{err}"));
                gittest::in_no_repo(&g.dir);
            }
            if let Some(setup) = tt.setup {
                setup(&g.dir);
            }
            let r = hypercase(&g, tt.dir, tt.args);
            let want = tt.want.replace("$DIR", &g.dir);
            assert!(
                r.code == tt.code && r.stdout.is_empty() && r.stderr == want,
                "hypercase {}: exit {}, stdout {:?}, stderr (-want +got):\n{}",
                tt.args.join(" "),
                r.code,
                r.stdout,
                diff::lines(want.as_bytes(), r.stderr.as_bytes())
            );
            if !tt.no_lock.is_empty() {
                let lock = fs::join(&[g.dir.as_str(), tt.no_lock]);
                assert!(
                    std::fs::symlink_metadata(&lock)
                        .is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound),
                    "hypercase {} leaves the lock file {}",
                    tt.args.join(" "),
                    tt.no_lock
                );
            }
        });
        (name, f)
    }));
}

/// Each section's name and bytes, escaped, a line each. Go: quoted.
fn quoted(ss: &[Section]) -> String {
    ss.iter()
        .map(|s| format!("{} \"{}\"\n", s.name, s.data.escape_ascii()))
        .collect()
}
