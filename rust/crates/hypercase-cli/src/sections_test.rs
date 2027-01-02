// Ported from github.com/sdboyer/hypercase/cmd/hypercase/sections_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// As in main_test.rs, the fixture is a Cargo workspace where Go's is a Go
// module, and its registries record Rust's test file patterns. Its
// languages are Go's, so that what sections writes is what
// testdata/sections.json records.

use std::collections::BTreeMap;

use hypercase::archive::{self, Section};
use hypercase::internal::conflict;
use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::registry::{
    self, Flaw, Format, INPUTS_NONE, Output as Declared, Path, Perturbation, Registry, Suite,
    TypeName, Update,
};
use hypercase::internal::root::top_dir;
use hypercase::internal::{base64, diff, osfs, subtree};
use hypercase::root;
use hypercase::snapshot;
use hypercase::toolchain::{LANG, MANIFEST, TEST_COMMAND};
use jenny::fs;

use crate::main_test::{
    WORKSPACE_MANIFEST, cases, dir_at, golden, hypercase, m_sheet, m_update, ok, reg_in, reg_path,
    run_in, stale_why, temp_dir, type_name, with_tests, write,
};
use crate::sections::read_sections;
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
/// of the Go root package and of the Rust package r write them: the hypercases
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
        formats: vec![Format {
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
        formats: vec![Format {
            dir: "sheet".to_owned(),
            description: SHEET_DESC.to_owned(),
            r#type: rust_type.clone(),
            ..Format::default()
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
/// no lock file. [`test_readers_on_paths`] has its refusals of each
/// component of the archive's path.
#[test]
fn test_sections_refuses() {
    const USAGE: &str = "usage: hypercase sections [--json] <archive>\n";
    let cobra_usage = usage_of(&["sections"]);
    let rust_file = format!(
        "{}/sheet/loop.hypercase",
        registry::dir_of(LANG.rust, &dir_at("r"))
    );
    struct Case {
        name: &'static str,
        /// Added to the fixture's files.
        files: Vec<(String, String)>,
        /// The prefix of the fixture's files left out.
        drop: String,
        /// The repository's .git removed.
        no_git: bool,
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
            want: "hypercase sections: no registry of the corpus root . declares the directory testdata/notes/, as a format's directory or the corpus of a suite over the raw input, so no update writes the files of testdata/notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.\n".to_owned(),
            ..usage("a corpus no registry declares", &["sections", "testdata/notes/loop.txtar"], "")
        },
        Case {
            files: vec![("testdata/notes/loop.txtar".to_owned(), SECTIONS_ARCHIVE.to_owned())],
            dir: "testdata/sheet",
            code: 1,
            want: "hypercase sections: no registry of the corpus root . declares the directory testdata/notes/, as a format's directory or the corpus of a suite over the raw input, so no update writes the files of ../notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.\n".to_owned(),
            ..usage("a corpus no registry declares, read from below the corpus root", &["sections", "../notes/loop.txtar"], "")
        },
        Case {
            files: vec![(format!("{}/sheet/loop.hypercase/out/print/outcome", registry::dir_of(LANG.go, &dir_at("."))), "passed\n".to_owned())],
            dir: "testdata/sheet",
            code: 1,
            want: "hypercase sections: ../hypercase/go/_top/sheet/loop.hypercase/out/print/outcome is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.\n".to_owned(),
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

/// The fixture of [`test_readers_on_paths`]: a workspace at the top of its
/// repository, whose corpus root is corp, with the registry of the package
/// at the root, which declares the corpus sheet, and the archive loop in the
/// directory of the corpus given: sheet, or notes, which no registry
/// declares. Go: pathsFiles.
fn paths_files(corpus: &str) -> BTreeMap<String, String> {
    let reg = Registry {
        update: m_update(),
        root_package: true,
        formats: vec![Format {
            dir: "sheet".to_owned(),
            description: "A spreadsheet.".to_owned(),
            r#type: m_sheet(),
            ..Format::default()
        }],
        ..Registry::default()
    };
    let mut files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (reg_path("."), reg_in("corp", &reg)),
        (
            format!("corp/testdata/{corpus}/loop.txtar"),
            "A1 is a number.\n-- in/sheet/A1 --\n4\n".to_owned(),
        ),
    ]);
    with_tests(&mut files, ".");
    files
}

/// [`snapshot::read_merged`] and sections give the same result for each
/// condition of each component of the archive's path, the corpus root's
/// `testdata/`, the corpus's directory and the archive: present, missing, a
/// dangling symbolic link, a link that resolves, and a regular file where a
/// directory belongs, or a directory where the archive belongs; and for an
/// archive's name that breaks the rule, under a missing `testdata/`. Each
/// condition is a row for the archive's own path and for its path through a
/// link to the top of the repository, which both readers read as the
/// archive's own path, and for a corpus the registries declare and one they
/// don't. Each row checks the exact message, which both give; whether
/// [`jenny::Error::is_not_exist`] is true of the error of each, and, where it
/// is, that no error in its source chain names a path on disk; and whether
/// the lock file is in `testdata/` after each. The order of the readers'
/// checks decides each row: a failure they find before they read the
/// registries, on the path's name or on a `testdata/` that is missing, a link
/// or no directory, is the same for a corpus no registry declares, and comes
/// before the lock; every other row of a corpus no registry declares fails as
/// that corpus's refusal, before the lock; and every other row of a declared
/// corpus takes the lock, whose file is then in `testdata/`. Each row has a
/// repository of its own. Go: TestReadersOnPaths.
#[test]
fn test_readers_on_paths() {
    const MISSING: &str = "reading corp/testdata/$C/loop.txtar: no such file or directory.\nName an archive that exists, and that can be read.";
    const LINK_FIX: &str =
        "\nRemove it, or replace it with a copy of what it names, if it names anything.";
    let td_link = format!(
        "corp/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.{LINK_FIX}"
    );
    let cdir_link =
        format!("testdata/ holds no symbolic links: corp/testdata/$C is one.{LINK_FIX}");
    let file_link =
        format!("testdata/ holds no symbolic links: corp/testdata/$C/loop.txtar is one.{LINK_FIX}");
    let symlink = |target: &str, name: &str| {
        std::os::unix::fs::symlink(target, name).unwrap_or_else(|err| panic!("{err}"))
    };
    let rename =
        |from: &str, to: &str| std::fs::rename(from, to).unwrap_or_else(|err| panic!("{err}"));
    let remove_all = |p: &str| osfs::remove_all(p).unwrap_or_else(|err| panic!("{err}"));
    let write_at = |p: &str| std::fs::write(p, "x\n").unwrap_or_else(|err| panic!("{err}"));
    // Each condition changes the corpus root's testdata/, td, whose
    // corpus's directory, cdir, has the archive, file, linking only to out,
    // a directory outside the repository.
    type Change<'a> = Box<dyn Fn(&str, &str, &str, &str) + 'a>;
    struct Cond<'a> {
        name: &'static str,
        set: Option<Change<'a>>,
        /// The archive's file name in the path given, if not loop.txtar.
        file: &'static str,
        /// The message on the declared corpus, $C its directory's name and
        /// $P the path given, or "" where both readers read the archive.
        want: String,
        not_exist: bool,
        /// The readers fail before they read the registries, and take no
        /// lock; else a declared corpus has the lock file in testdata/
        /// after each reader.
        before: bool,
    }
    fn cond<'a>(name: &'static str, set: Change<'a>, want: &str) -> Cond<'a> {
        Cond {
            name,
            set: Some(set),
            file: "",
            want: want.to_owned(),
            not_exist: false,
            before: false,
        }
    }
    let table = vec![
        Cond {
            name: "every component present",
            set: None,
            file: "",
            want: String::new(),
            not_exist: false,
            before: false,
        },
        Cond {
            not_exist: true,
            before: true,
            ..cond(
                "no testdata/",
                Box::new(|td, _, _, _| remove_all(td)),
                MISSING,
            )
        },
        Cond {
            before: true,
            ..cond(
                "testdata/ a dangling symbolic link",
                Box::new(|td, _, _, out| {
                    remove_all(td);
                    symlink(&fs::join(&[out, "gone"]), td);
                }),
                &td_link,
            )
        },
        Cond {
            before: true,
            ..cond(
                "testdata/ a symbolic link that resolves",
                Box::new(|td, _, _, out| {
                    rename(td, &fs::join(&[out, "testdata"]));
                    symlink(&fs::join(&[out, "testdata"]), td);
                }),
                &td_link,
            )
        },
        Cond {
            before: true,
            ..cond(
                "testdata/ a regular file",
                Box::new(|td, _, _, _| {
                    remove_all(td);
                    write_at(td);
                }),
                "corp/testdata is not a directory, and a corpus root's testdata/ is one.\nRename it, or delete it.",
            )
        },
        Cond {
            not_exist: true,
            ..cond(
                "no corpus's directory",
                Box::new(|_, cdir, _, _| remove_all(cdir)),
                MISSING,
            )
        },
        cond(
            "the corpus's directory a dangling symbolic link",
            Box::new(|_, cdir, _, out| {
                remove_all(cdir);
                symlink(&fs::join(&[out, "gone"]), cdir);
            }),
            &cdir_link,
        ),
        cond(
            "the corpus's directory a symbolic link that resolves",
            Box::new(|_, cdir, _, out| {
                rename(cdir, &fs::join(&[out, "corpus"]));
                symlink(&fs::join(&[out, "corpus"]), cdir);
            }),
            &cdir_link,
        ),
        cond(
            "the corpus's directory a regular file",
            Box::new(|_, cdir, _, _| {
                remove_all(cdir);
                write_at(cdir);
            }),
            "corp/testdata/$C is not a directory, and a corpus's directory, testdata/<corpus>/, is one.\nRename it, or delete it.",
        ),
        Cond {
            not_exist: true,
            ..cond(
                "no archive",
                Box::new(|_, _, file, _| remove_all(file)),
                MISSING,
            )
        },
        cond(
            "the archive a dangling symbolic link",
            Box::new(|_, _, file, out| {
                remove_all(file);
                symlink(&fs::join(&[out, "gone"]), file);
            }),
            &file_link,
        ),
        cond(
            "the archive a symbolic link that resolves",
            Box::new(|_, _, file, out| {
                rename(file, &fs::join(&[out, "loop.txtar"]));
                symlink(&fs::join(&[out, "loop.txtar"]), file);
            }),
            &file_link,
        ),
        cond(
            "the archive a directory",
            Box::new(|_, _, file, _| {
                remove_all(file);
                std::fs::create_dir(file).unwrap_or_else(|err| panic!("{err}"));
            }),
            "corp/testdata/$C/loop.txtar is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it.",
        ),
        Cond {
            file: "Loop.txtar",
            before: true,
            ..cond(
                "a name that breaks the rule, and no testdata/",
                Box::new(|td, _, _, _| remove_all(td)),
                &format!(
                    "$P: the archive's name, \"Loop\", breaks the naming rule: {}, so no test runs on it, and no update writes its files, so no run reads it as an input.\nRename the archive.",
                    archive::NAME_RULE
                ),
            )
        },
    ];
    let mut rows: Vec<(String, Box<dyn FnOnce() + '_>)> = Vec::new();
    for c in &table {
        for declared in [true, false] {
            for through in [false, true] {
                let mut name = format!(
                    "{}/{}",
                    c.name,
                    if declared { "declared" } else { "undeclared" }
                );
                if through {
                    name.push_str("/through a link");
                }
                let f: Box<dyn FnOnce() + '_> = Box::new(move || {
                    let corpus = if declared { "sheet" } else { "notes" };
                    let g = Repo::new();
                    write(&g, &paths_files(corpus));
                    let td = fs::join(&[g.dir.as_str(), "corp/testdata"]);
                    let cdir = fs::join(&[td.as_str(), corpus]);
                    let out = Repo { dir: temp_dir() };
                    if let Some(set) = &c.set {
                        set(
                            &td,
                            &cdir,
                            &fs::join(&[cdir.as_str(), "loop.txtar"]),
                            &out.dir,
                        );
                    }
                    // dir is the directory sections runs in, and the top of
                    // the repository the path given goes through.
                    let links = Repo { dir: temp_dir() };
                    let dir = if through {
                        let dir = fs::join(&[links.dir.as_str(), "link"]);
                        symlink(&g.dir, &dir);
                        dir
                    } else {
                        g.dir.clone()
                    };
                    let file = if c.file.is_empty() {
                        "loop.txtar"
                    } else {
                        c.file
                    };
                    let p = fs::join(&[dir.as_str(), "corp/testdata", corpus, file]);
                    let (mut want, mut not_exist) = (c.want.clone(), c.not_exist);
                    let lock = declared && !c.before;
                    if !declared && !c.before {
                        want = "no registry of the corpus root corp declares the directory testdata/notes/, as a format's directory or the corpus of a suite over the raw input, so no update writes the files of corp/testdata/notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.".to_owned();
                        not_exist = false;
                    }
                    let want = want.replace("$C", corpus).replace("$P", &p);
                    let resolved = std::fs::canonicalize(&g.dir)
                        .unwrap_or_else(|err| panic!("{err}"))
                        .to_string_lossy()
                        .into_owned();
                    let on_disk = [g.dir.clone(), resolved, dir.clone(), out.dir.clone()];
                    let lock_file = fs::join(&[td.as_str(), ".hypercase.lock"]);
                    let mut failed = Vec::new();
                    // Checks whether the lock file, testdata/.hypercase.lock,
                    // is there after reader, as it is where reader takes the
                    // lock, then removes it, so that the next reader's check
                    // is of that reader alone.
                    let check_lock = |reader: &str, failed: &mut Vec<String>| {
                        let got = std::fs::symlink_metadata(&lock_file).is_ok();
                        if got != lock {
                            failed.push(format!(
                                "after {reader}, the lock file {lock_file} is there: {got}, want {lock}"
                            ));
                        }
                        if got {
                            std::fs::remove_file(&lock_file).unwrap_or_else(|err| panic!("{err}"));
                        }
                    };
                    let check_err = |reader: &str, err: &jenny::Error, failed: &mut Vec<String>| {
                        if err.is_not_exist() != not_exist {
                            failed.push(format!(
                                "for {reader}'s error, is_not_exist is {}, want {not_exist}:\n{err}",
                                err.is_not_exist()
                            ));
                        }
                        if !not_exist {
                            return;
                        }
                        let mut e: Option<&(dyn std::error::Error + 'static)> = Some(err);
                        while let Some(cur) = e {
                            for d in &on_disk {
                                if cur.to_string().contains(d.as_str()) {
                                    failed.push(format!(
                                        "{reader}'s error wraps one that names the path on disk {d}:\n{cur}"
                                    ));
                                }
                            }
                            e = cur.source();
                        }
                    };

                    let corp = root::find(&g.dir, "corp").unwrap_or_else(|err| panic!("{err}"));
                    let merged = snapshot::read_merged(&corp, &p);
                    match &merged {
                        Err(err) if want.is_empty() => {
                            failed.push(format!("read_merged fails:\n{err}"))
                        }
                        Err(err) => {
                            if err.to_string() != want {
                                failed.push(format!("read_merged gives {err}, want:\n{want}"));
                            }
                            check_err("read_merged", err, &mut failed);
                        }
                        Ok(_) if !want.is_empty() => {
                            failed.push(format!("read_merged reads the archive, want:\n{want}"))
                        }
                        Ok(_) => {}
                    }
                    check_lock("read_merged", &mut failed);

                    let r = run_in(&dir, "", Some(&gittest::env()), &["sections", &p]);
                    if want.is_empty() {
                        let names: String = merged.as_ref().map_or(String::new(), |a| {
                            a.archive()
                                .sections
                                .iter()
                                .map(|s| format!("{}\n", s.name))
                                .collect()
                        });
                        if r.code != 0 || !r.stderr.is_empty() || r.stdout != names {
                            failed.push(format!(
                                "sections: exit {}, stderr {:?}, stdout {:?}, want the names of the sections read_merged reads:\n{names}",
                                r.code, r.stderr, r.stdout
                            ));
                        }
                    } else {
                        let w = format!("hypercase sections: {want}\n");
                        if r.code != 1 || !r.stdout.is_empty() || r.stderr != w {
                            failed.push(format!(
                                "sections: exit {}, stdout {:?}, stderr (-want +got):\n{}",
                                r.code,
                                r.stdout,
                                diff::lines(w.as_bytes(), r.stderr.as_bytes())
                            ));
                        }
                    }
                    check_lock("sections", &mut failed);
                    if !want.is_empty() {
                        match read_sections(&dir, &p) {
                            Err(err) => check_err("sections", &err, &mut failed),
                            Ok(_) => failed.push("sections reads the archive".to_owned()),
                        }
                    }
                    assert!(failed.is_empty(), "{}", failed.join("\n"));
                });
                rows.push((name, f));
            }
        }
    }
    cases(rows);
}

/// Each section's name and bytes, escaped, a line each. Go: quoted.
fn quoted(ss: &[Section]) -> String {
    ss.iter()
        .map(|s| format!("{} \"{}\"\n", s.name, s.data.escape_ascii()))
        .collect()
}
