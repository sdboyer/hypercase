// Ported from github.com/sdboyer/hypercase/cmd/hypercase/usage_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use hypercase::internal::diff;
use hypercase::internal::gittest::Repo;

use crate::cobra::Cmd;
use crate::main_test::{
    Output, cases, fails, golden, hypercase, module, ok, revisions, run_in, temp_dir,
};

/// Runs the command with `args` in a new, empty directory. Go: run, given
/// t.TempDir().
fn run_apart(args: &[&str]) -> Output {
    let t = Repo { dir: temp_dir() };
    run_in(&t.dir, "", None, args)
}

/// The usage of the command that `words` name, from the root, none naming
/// the root itself. Go: usageOf.
pub(crate) fn usage_of(words: &[&str]) -> String {
    let tree = crate::commands();
    let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
    let (cmd, _, found) = tree.find(&words);
    if let Err(r) = found {
        panic!("{words:?}: {r:?}");
    }
    tree.usage(cmd)
}

/// Go: TestUsage. A command line the command doesn't take exits 2, and a
/// revision that names no commit exits 1, each saying why. A range is no
/// commit, though git rev-parse prints the commits it names.
#[test]
fn test_usage() {
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), module(&[])]);
    let (c0, c1) = (c[0].as_str(), c[1].as_str());
    const USAGE: &str = "usage: hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>\n";
    const COBRA_USAGE: &str = "Usage:\n  hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>\n";
    let root = usage_of(&[]);
    let help = usage_of(&["help"]);
    // A line that names no command and asks for no help writes the usage
    // on stderr, and exits 2.
    let none: [&[&str]; 4] = [&[], &["--"], &["--", "report"], &["--help=false"]];
    for args in none {
        let r = hypercase(&g, "", args);
        assert!(
            r.code == 2 && r.stdout.is_empty() && r.stderr == root,
            "hypercase {}: exit {}, stdout {:?}, stderr (-want +got):\n{}",
            args.join(" "),
            r.code,
            r.stdout,
            diff::lines(root.as_bytes(), r.stderr.as_bytes())
        );
    }
    let table: Vec<(i32, Vec<&str>, String)> = vec![
        (
            2,
            vec!["nope"],
            format!("hypercase: unknown command \"nope\" for \"hypercase\"\n{root}"),
        ),
        // The help command refuses a topic that names no command, and
        // words after a command's name.
        (
            2,
            vec!["help", "nope"],
            format!("hypercase help: unknown command \"nope\" for \"hypercase\"\n{help}"),
        ),
        (
            2,
            vec!["help", "report", "extra"],
            format!(
                "hypercase help: a topic is a command's name alone, and \"extra\" follows \"hypercase report\"\n{help}"
            ),
        ),
        (
            2,
            vec!["help", "report", "--", "x"],
            format!(
                "hypercase help: a topic is a command's name alone, and \"--\" follows \"hypercase report\"\n{help}"
            ),
        ),
        (
            2,
            vec!["help", "report", "--help"],
            format!(
                "hypercase help: a topic is a command's name alone, and \"--help\" follows \"hypercase report\"\n{help}"
            ),
        ),
        // hypercase has no completion command, and no hidden one of
        // cobra's for a shell's completion script.
        (
            2,
            vec!["completion", "bash"],
            format!("hypercase: unknown command \"completion\" for \"hypercase\"\n{root}"),
        ),
        (
            2,
            vec!["__complete", "strip", "--"],
            format!("hypercase: unknown command \"__complete\" for \"hypercase\"\n{root}"),
        ),
        (
            2,
            vec!["__completeNoDesc", "strip", "--"],
            format!("hypercase: unknown command \"__completeNoDesc\" for \"hypercase\"\n{root}"),
        ),
        // A flag before the command's name is the root's, which takes none
        // but help.
        (
            2,
            vec!["--format", "text", "report", c0, c1],
            format!("hypercase: unknown flag: --format\n{root}"),
        ),
        (
            2,
            vec!["--root", ".", "report", c0, c1],
            format!("hypercase: unknown flag: --root\n{root}"),
        ),
        (
            2,
            vec!["-x", "report", c0, c1],
            format!("hypercase: unknown shorthand flag: 'x' in -x\n{root}"),
        ),
        (
            2,
            vec!["report", c0],
            format!("hypercase report takes two revisions, and was given 1.\n{USAGE}"),
        ),
        // The flags' values are checked before the number of revisions.
        (
            2,
            vec!["report", "--format", "md", c0],
            format!("hypercase report: --format is html, text or markdown, not \"md\".\n{USAGE}"),
        ),
        (
            2,
            vec!["report", "--nope", c0, c0],
            format!("hypercase report: unknown flag: --nope\n{COBRA_USAGE}"),
        ),
        (
            2,
            vec!["report", "-nope", c0, c0],
            format!("hypercase report: unknown shorthand flag: 'n' in -nope\n{COBRA_USAGE}"),
        ),
        (
            2,
            vec!["report", "--format"],
            format!("hypercase report: flag needs an argument: --format\n{COBRA_USAGE}"),
        ),
        (
            2,
            vec!["report", "--max-bytes", "many", c0, c0],
            r#"hypercase report: invalid argument "many" for "--max-bytes" flag: "#.to_owned(),
        ),
        // --help writes the help only if every flag parses, and after a
        // flag that takes a value, it is that value.
        (
            2,
            vec!["report", "--nope", "--help"],
            format!("hypercase report: unknown flag: --nope\n{COBRA_USAGE}"),
        ),
        (
            2,
            vec!["report", "--help", "--nope"],
            format!("hypercase report: unknown flag: --nope\n{COBRA_USAGE}"),
        ),
        (
            2,
            vec!["report", "--format", "--help"],
            format!(
                "hypercase report: --format is html, text or markdown, not \"--help\".\n{USAGE}"
            ),
        ),
        (
            1,
            vec!["report", c0, "nope"],
            "hypercase report: nope names no commit in this repository\n".to_owned(),
        ),
        (
            1,
            vec!["report", "--", "-x", c0],
            "hypercase report: -x names no commit in this repository\n".to_owned(),
        ),
        (
            1,
            vec!["report", "--", c0, "--all"],
            "hypercase report: --all names no commit in this repository\n".to_owned(),
        ),
        // Flags end at the first revision, so an argument after it is one
        // too.
        (
            1,
            vec!["report", c0, "-x"],
            "hypercase report: -x names no commit in this repository\n".to_owned(),
        ),
        (
            1,
            vec!["report", c0, "--format"],
            "hypercase report: --format names no commit in this repository\n".to_owned(),
        ),
        (
            2,
            vec!["report", "-x", c0],
            format!("hypercase report: unknown shorthand flag: 'x' in -x\n{COBRA_USAGE}"),
        ),
        (
            2,
            vec!["report", c0, "--format", "text", c1],
            format!("hypercase report takes two revisions, and was given 4.\n{USAGE}"),
        ),
    ];
    for (code, args, want) in &table {
        fails(&g, "", *code, args, &[want]);
    }
    for r in [
        format!("{c0}..{c1}"),
        format!("{c0}...{c1}"),
        "main~1..main".to_owned(),
    ] {
        let want = format!("hypercase report: {r} names no commit in this repository\n");
        fails(&g, "", 1, &["report", &r, c1], &[&want]);
        fails(&g, "", 1, &["report", c0, &r], &[&want]);
    }
    let outside = Repo { dir: temp_dir() };
    fails(
        &outside,
        "",
        1,
        &["report", "a", "b"],
        &["hypercase report: git rev-parse: fatal: not a git repository"],
    );
}

/// Go: TestMarkdownUsage. --format takes html, text or markdown,
/// --view-url and --max-bytes are given only with --format markdown, and
/// never together, --max-bytes is above 0 and --view-url is an absolute
/// http or https URL; each is a usage error otherwise, checked before the
/// revisions are read. --max-bytes is refused beside --view-url even at its
/// default. A cap too small for the state and the line saying where the
/// details stop fails the report, writing nothing.
#[test]
fn test_markdown_usage() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[("x", "An input.\n-- out/evaluate/go/outcome --\npassed\n")]),
        ],
    );
    const USAGE: &str = "usage: hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>";
    const MARKDOWN_ONLY: &str = "hypercase report: --view-url and --max-bytes shape the Markdown report, and are given only with --format markdown.";
    const NOT_TOGETHER: &str = "hypercase report: --view-url leaves the details out of the Markdown report, and --max-bytes caps them, so the two are not given together.";
    let table: &[(&[&str], &str)] = &[
        (
            &["--format", "md"],
            r#"hypercase report: --format is html, text or markdown, not "md"."#,
        ),
        (
            &["--format", "TEXT"],
            r#"hypercase report: --format is html, text or markdown, not "TEXT"."#,
        ),
        (
            &["--format", ""],
            r#"hypercase report: --format is html, text or markdown, not ""."#,
        ),
        (&["--view-url", "https://example.com/v"], MARKDOWN_ONLY),
        (&["--format", "html", "--max-bytes", "100"], MARKDOWN_ONLY),
        (&["--format", "text", "--max-bytes", "100"], MARKDOWN_ONLY),
        (
            &["--format", "text", "--view-url", "https://example.com/v"],
            MARKDOWN_ONLY,
        ),
        (
            &[
                "--format",
                "markdown",
                "--view-url",
                "https://example.com/v",
                "--max-bytes",
                "100",
            ],
            NOT_TOGETHER,
        ),
        (
            &[
                "--format",
                "markdown",
                "--max-bytes",
                "60000",
                "--view-url",
                "https://example.com/v",
            ],
            NOT_TOGETHER,
        ),
        (
            &["--format", "markdown", "--max-bytes", "0"],
            "hypercase report: --max-bytes is a number of bytes above 0, not 0.",
        ),
        (
            &["--format", "markdown", "--max-bytes", "-5"],
            "hypercase report: --max-bytes is a number of bytes above 0, not -5.",
        ),
        (
            &["--format", "markdown", "--view-url", "view.html"],
            r#"hypercase report: --view-url "view.html" is not an absolute http or https URL."#,
        ),
        (
            &["--format", "markdown", "--view-url", "javascript:alert(1)"],
            r#"hypercase report: --view-url "javascript:alert(1)" is not an absolute http or https URL."#,
        ),
        (
            &[
                "--format",
                "markdown",
                "--view-url",
                "https://example.com/a b",
            ],
            r#"hypercase report: --view-url "https://example.com/a b" is not an absolute http or https URL."#,
        ),
        (
            &["--format", "markdown", "--view-url", ""],
            r#"hypercase report: --view-url "" is not an absolute http or https URL."#,
        ),
        (
            &["--format", "markdown", "--view-url="],
            r#"hypercase report: --view-url "" is not an absolute http or https URL."#,
        ),
    ];
    for (flags, want) in table {
        // The revisions name no commit, so a run that passed the flags
        // would fail with exit 1, not 2.
        let args: Vec<&str> = ["report"]
            .iter()
            .chain(flags.iter())
            .chain(["nope", "nope"].iter())
            .copied()
            .collect();
        fails(&g, "", 2, &args, &[&format!("{want}\n{USAGE}\n")]);
    }
    fails(
        &g,
        "",
        1,
        &[
            "report",
            "--format",
            "markdown",
            "--max-bytes",
            "100",
            &c[0],
            &c[1],
        ],
        &[
            "hypercase report: writing the report: the state and the line that says where the details stop take ",
        ],
    );
    let r = hypercase(
        &g,
        "",
        &[
            "report",
            "--format",
            "markdown",
            "--max-bytes",
            "1000",
            &c[0],
            &c[1],
        ],
    );
    assert!(
        r.code == 0 && r.stdout.len() <= 1000,
        "report --format markdown --max-bytes 1000: exit {}, {} bytes:\n{}{}",
        r.code,
        r.stdout.len(),
        r.stdout,
        r.stderr
    );
}

/// Command lines past Go's tests, each with what Go's command writes on
/// stderr, after the path of the command given, and the exit code; each
/// writes nothing on stdout. A refusal by cobra or pflag is followed by
/// the usage of the command given. The words that name a command, the
/// value of a flag the root reads and how pflag reads a run of shorthands
/// come from cobra and pflag, as do the commands they suggest for a word
/// that names none.
#[test]
fn test_command_lines() {
    let root = usage_of(&[]);
    let report = usage_of(&["report"]);
    let strip = usage_of(&["strip"]);
    let help = usage_of(&["help"]);
    const REPORT_USE: &str = "usage: hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>\n";
    let table: Vec<(Vec<&str>, i32, String)> = vec![
        (
            vec!["-é"],
            2,
            format!("hypercase: unknown shorthand flag: 'Ã' in -é\n{root}"),
        ),
        (
            vec!["report", "-é"],
            2,
            format!("hypercase report: unknown shorthand flag: 'Ã' in -é\n{report}"),
        ),
        (
            vec!["-hx"],
            2,
            format!("hypercase: unknown shorthand flag: 'x' in -x\n{root}"),
        ),
        (
            vec!["-h="],
            2,
            format!("hypercase: unknown shorthand flag: '=' in -=\n{root}"),
        ),
        (
            vec!["-h=x"],
            2,
            format!("hypercase: invalid argument \"x\" for \"-h, --help\" flag: strconv.ParseBool: parsing \"x\": invalid syntax\n{root}"),
        ),
        (
            vec!["--help=maybe"],
            2,
            format!("hypercase: invalid argument \"maybe\" for \"-h, --help\" flag: strconv.ParseBool: parsing \"maybe\": invalid syntax\n{root}"),
        ),
        (
            vec!["repor"],
            2,
            format!("hypercase: unknown command \"repor\" for \"hypercase\"\n\nDid you mean this?\n\treport\n\n{root}"),
        ),
        (
            vec!["vie"],
            2,
            format!("hypercase: unknown command \"vie\" for \"hypercase\"\n\nDid you mean this?\n\tview\n\n{root}"),
        ),
        (
            vec!["s"],
            2,
            format!("hypercase: unknown command \"s\" for \"hypercase\"\n\nDid you mean this?\n\tstrip\n\n{root}"),
        ),
        (
            vec!["VIEW"],
            2,
            format!("hypercase: unknown command \"VIEW\" for \"hypercase\"\n\nDid you mean this?\n\tview\n\n{root}"),
        ),
        (
            vec!["tsrip"],
            2,
            format!("hypercase: unknown command \"tsrip\" for \"hypercase\"\n\nDid you mean this?\n\tstrip\n\n{root}"),
        ),
        (
            vec!["help", "repot"],
            2,
            format!("hypercase help: unknown command \"repot\" for \"hypercase\"\n\nDid you mean this?\n\treport\n\n{help}"),
        ),
        // pflag passes over a word that starts with -test., a go test flag.
        (
            vec!["-test.v", "report"],
            2,
            format!("hypercase report takes two revisions, and was given 0.\n{REPORT_USE}"),
        ),
        // An empty word is no command's name, and is report's argument.
        (
            vec!["", "report"],
            2,
            format!("hypercase report takes two revisions, and was given 1.\n{REPORT_USE}"),
        ),
        (
            vec!["report", "-h="],
            2,
            format!("hypercase report: unknown shorthand flag: '=' in -=\n{report}"),
        ),
        (
            vec!["report", "---x"],
            2,
            format!("hypercase report: bad flag syntax: ---x\n{report}"),
        ),
        (
            vec!["report", "--=x"],
            2,
            format!("hypercase report: bad flag syntax: --=x\n{report}"),
        ),
        (
            vec!["report", "-=x"],
            2,
            format!("hypercase report: unknown shorthand flag: '=' in -=x\n{report}"),
        ),
        (
            vec!["report", "-'"],
            2,
            format!("hypercase report: unknown shorthand flag: '\\'' in -'\n{report}"),
        ),
        (
            vec!["report", "-\""],
            2,
            format!("hypercase report: unknown shorthand flag: '\"' in -\"\n{report}"),
        ),
        (
            vec!["report", "--max-bytes", "99999999999999999999"],
            2,
            format!("hypercase report: invalid argument \"99999999999999999999\" for \"--max-bytes\" flag: strconv.ParseInt: parsing \"99999999999999999999\": value out of range\n{report}"),
        ),
        (
            vec!["strip", "--gaps=maybe", "--gaps"],
            2,
            format!("hypercase strip: invalid argument \"maybe\" for \"--gaps\" flag: strconv.ParseBool: parsing \"maybe\": invalid syntax\n{strip}"),
        ),
        (
            vec!["strip", "--gaps", "--gaps=maybe"],
            2,
            format!("hypercase strip: invalid argument \"maybe\" for \"--gaps\" flag: strconv.ParseBool: parsing \"maybe\": invalid syntax\n{strip}"),
        ),
        (
            vec!["view", "x", "y"],
            2,
            "hypercase view takes no arguments, and was given 2; name the revision to compare with --base, or the one to show with --rev.\nusage: hypercase view [--root dir] [--base rev] [--rev rev] [--json]\n".to_owned(),
        ),
    ];
    cases(table.into_iter().map(|(args, code, want)| {
        let name = format!("{args:?}");
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let r = run_apart(&args);
            assert!(
                r.code == code && r.stdout.is_empty() && r.stderr == want,
                "hypercase {}: exit {}, want {code}, stdout {:?}, stderr (-want +got):\n{}",
                args.join(" "),
                r.code,
                r.stdout,
                diff::lines(want.as_bytes(), r.stderr.as_bytes())
            );
        });
        (name, f)
    }));
}

/// Go: TestHelp. --help, -h and the help command each write a command's
/// help, cobra's, on stdout, and exit 0, writing nothing on stderr, and so
/// does --help before the command's name. The goldens record each
/// command's.
#[test]
fn test_help() {
    let all: [&[&str]; 4] = [&[], &["report"], &["strip"], &["view"]];
    cases(all.into_iter().map(|words| {
        let name = match words.first() {
            Some(w) => format!("help-{w}"),
            None => "help".to_owned(),
        };
        let n = name.clone();
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let with = |before: &[&'static str], after: &[&'static str]| -> Vec<&'static str> {
                before.iter().chain(words).chain(after).copied().collect()
            };
            let lines = [
                with(&[], &["--help"]),
                with(&[], &["-h"]),
                with(&["help"], &[]),
                with(&["--help"], &[]),
            ];
            let mut first = String::new();
            for (i, args) in lines.iter().enumerate() {
                let r = run_apart(args);
                assert!(
                    r.code == 0 && r.stderr.is_empty(),
                    "hypercase {}: exit {}, stderr {:?}",
                    args.join(" "),
                    r.code,
                    r.stderr
                );
                if i == 0 {
                    golden(&format!("{n}.txt"), &r.stdout);
                    first = r.stdout;
                } else {
                    assert!(
                        r.stdout == first,
                        "hypercase {} wrote another help than --help (-want +got):\n{}",
                        args.join(" "),
                        diff::lines(first.as_bytes(), r.stdout.as_bytes())
                    );
                }
            }
        });
        (name, f)
    }));
    // --help and -h among a command's flags write its help whatever
    // arguments follow: arguments the command refuses, and the help
    // command's topic, where they write the help command's own help.
    let table: [(&[&str], &str); 4] = [
        (
            &["report", "--help", "x", "y", "z"],
            "hypercase report [--root dir]",
        ),
        (
            &["strip", "--gaps", "-h", "x"],
            "hypercase strip [--root dir]",
        ),
        (&["help", "--help", "nope"], "hypercase help [command]"),
        (&["-h", "help", "nope"], "hypercase help [command]"),
    ];
    for (args, want) in table {
        let r = run_apart(args);
        assert!(
            r.code == 0 && r.stderr.is_empty() && r.stdout.contains(&format!("Usage:\n  {want}")),
            "hypercase {}: exit {}, stdout {:?}, stderr {:?}",
            args.join(" "),
            r.code,
            r.stdout,
            r.stderr
        );
    }
}

/// Go: TestRepeatedFlags, report's half. It records today's behavior, a
/// known gap, #150: report takes a flag given twice, the last value
/// winning, where strip refuses one (test_strip_usage).
#[test]
fn test_repeated_flags() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[("x", "An input.\n-- out/evaluate/go/outcome --\npassed\n")]),
        ],
    );
    let got = ok(
        &g,
        "",
        &[
            "report", "--format", "html", "--format", "text", &c[0], &c[1],
        ],
    );
    let want = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(
        got == want,
        "report --format html --format text wrote:\n{got}\nwant the plain text:\n{want}"
    );
}

/// Go: TestRepeatedFlags, view's half. It records today's behavior, a
/// known gap, #150: view takes an empty --base as if none were given.
#[test]
#[ignore = "catch-up: C8"]
fn test_repeated_flags_view() {
    let g = Repo::new();
    revisions(
        &g,
        &[
            module(&[]),
            module(&[("x", "An input.\n-- out/evaluate/go/outcome --\npassed\n")]),
        ],
    );
    let got = ok(&g, "", &["view", "--base=", "--json"]);
    let want = ok(&g, "", &["view", "--json"]);
    assert!(
        got == want,
        "view --base= --json wrote another model than view --json (-want +got):\n{}",
        diff::lines(want.as_bytes(), got.as_bytes())
    );
}

/// The view isn't ported yet: the command reads its flags, and then exits
/// 1, saying so, before it reads the repository. Catch-up part C8, the
/// view, replaces this test with the ports of Go's tests of it.
#[test]
fn test_not_ported() {
    let table: [&[&str]; 2] = [
        &["view"],
        &["view", "--root", "x", "--base", "a", "--rev", "b", "--json"],
    ];
    const WANT: &str = "hypercase view: the view isn't ported to Rust yet\n";
    for args in table {
        let r = run_apart(args);
        assert!(
            r.code == 1 && r.stdout.is_empty() && r.stderr == WANT,
            "hypercase {}: exit {}, stdout {:?}, stderr {:?}, want exit 1 and stderr {WANT:?}",
            args.join(" "),
            r.code,
            r.stdout,
            r.stderr
        );
    }
}

/// Go: TestSingleDash. Every long flag of every command, help's among
/// them, given with one dash, as -format, is a usage error, which pflag
/// reports as shorthand flags that aren't defined: it exits 2, writes the
/// error and the command's usage on stderr, and nothing on stdout. The
/// flags are found by walking the command tree, so a flag added later is
/// covered.
#[test]
fn test_single_dash() {
    let tree = crate::commands();
    let mut n = 0;
    for cmd in tree.commands() {
        let path = tree.path(cmd);
        let words: Vec<&str> = path.split(' ').skip(1).collect();
        for (name, shorthand) in tree.flags(cmd) {
            n += 1;
            let dashed = format!("-{name}");
            let mut lines = vec![[&words[..], &[dashed.as_str()]].concat()];
            if !tree.has_subcommands(cmd) {
                // With a value, as -format markdown.
                lines.push([&words[..], &[dashed.as_str(), "x"]].concat());
            }
            // pflag reads -help as -h, the help flag's shorthand, then
            // fails on the rest, -elp.
            let rest = match shorthand {
                Some(c) if name.starts_with(c) => &name[1..],
                _ => name,
            };
            let first = rest.chars().next().expect("a flag has a name");
            let want = format!(
                "{path}: unknown shorthand flag: '{first}' in -{rest}\n{}",
                usage_of(&words)
            );
            for args in lines {
                let r = run_apart(&args);
                assert!(
                    r.code == 2 && r.stdout.is_empty() && r.stderr == want,
                    "hypercase {}: exit {}, stdout {:?}, stderr (-want +got):\n{}",
                    args.join(" "),
                    r.code,
                    r.stdout,
                    diff::lines(want.as_bytes(), r.stderr.as_bytes())
                );
            }
        }
    }
    assert!(n > 0, "the command tree has no flags");
}

/// Go: TestCommandSettings, over the Rust command table. Every command,
/// the help command among them, keeps its usage line as its table writes
/// it, after the path of the command above it, without cobra's [flags],
/// and reads its flags only before its first argument; and the tree has
/// three commands of hypercase's own. Go's other checks have no
/// counterpart here, each true by construction: that every command leaves
/// its errors and usage to exit (SilenceErrors and SilenceUsage), as
/// cobra::Tree returns what it refuses and writes nothing; that every
/// command under the root has an Args validator, as cobra::Command's check
/// is no Option; and that hypercase's own commands run with RunE, which
/// returns their error, as a Runner returns its failure, and Rust has no
/// Run beside it.
#[test]
fn test_command_settings() {
    let tree = crate::commands();
    let mut own = Vec::new();
    for cmd in tree.commands() {
        let path = tree.path(cmd);
        let use_line = tree.use_line(cmd);
        if cmd != Cmd::ROOT {
            let rest = use_line
                .strip_prefix("hypercase ")
                .unwrap_or_else(|| panic!("{path}: use line {use_line:?}"));
            assert!(
                rest.starts_with(path.split(' ').nth(1).expect("a command's name")),
                "{path}: use line {use_line:?}"
            );
        }
        assert!(
            !use_line.contains("[flags]"),
            "{path}: use line {use_line:?} has cobra's [flags]"
        );
        // A command whose flags it read after an argument would fail on
        // the unknown flag behind the word.
        let parsed = tree
            .parse_flags(cmd, &["word".to_owned(), "--no-such-flag".to_owned()])
            .unwrap_or_else(|r| panic!("{path}: {r:?}"));
        assert!(
            parsed.args.len() == 2,
            "{path}: the flags end at the first argument, leaving {:?}",
            parsed.args
        );
        if cmd != Cmd::ROOT && !tree.is_help(cmd) {
            own.push(path);
        }
    }
    assert!(
        own == ["hypercase report", "hypercase strip", "hypercase view"],
        "the tree's commands of hypercase's own are {own:?}, want report, strip and view"
    );
}

/// Go: TestMissingBlob. An archive whose blob the object store has lost
/// fails the report, naming the archive, the revision and the object, and
/// writes nothing on stdout.
#[test]
fn test_missing_blob() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[("x", "A case.\n-- out/calc/go/outcome --\npassed\n")]),
        ],
    );
    let hash = g
        .git(&["rev-parse", &format!("{}:testdata/sheet/x.txtar", c[1])])
        .trim()
        .to_owned();
    let obj = format!("{}/.git/objects/{}/{}", g.dir, &hash[..2], &hash[2..]);
    std::fs::remove_file(&obj).unwrap_or_else(|err| panic!("{obj}: {err}"));
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: reading testdata/sheet/x.txtar at {}: readfile testdata/sheet/x.txtar: git cat-file finds no object {hash} in the repository\n",
            c[1]
        )],
    );
}

/// Go: TestArchiveForm. The report fails on a section it places, and whose
/// form it can't read, naming the archive, the revision and the section. A
/// section it can't place is a problem instead (test_problems).
#[test]
fn test_archive_form() {
    const HEAD: &str = "An input.\n-- in/sheet/A1 --\n1\n";
    let table: &[(&str, &str, &str)] = &[
        (
            "empty",
            "-- out/calc/go/outcome --\n-- out/calc/go/stdout.txt --\n1\n",
            "out/calc/go/outcome: an outcome is lines, each ending with a newline, with no carriage return",
        ),
        (
            "two states",
            "-- out/calc/go/outcome --\npassed\npassed\n",
            r#"out/calc/go/outcome: the outcome line "passed" is not one an outcome file holds: the state's line is followed by a line of codes, then a line of reads, each at most once"#,
        ),
        (
            "no state",
            "-- out/calc/go/outcome --\nfine\n",
            r#"out/calc/go/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "fine""#,
        ),
        (
            "the word blocked, which no outcome states",
            "-- out/calc/go/outcome --\nblocked parse\n",
            r#"out/calc/go/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "blocked""#,
        ),
        (
            "panicked with detail",
            "-- out/calc/go/outcome --\npanicked boom\n",
            "out/calc/go/outcome: panicked has no detail",
        ),
        (
            "stopped at nothing",
            "-- out/calc/go/outcome --\nstopped\n",
            "out/calc/go/outcome: stopped is followed by the converter where converting stopped",
        ),
        (
            "skipped for no reason",
            "-- out/calc/go/outcome --\nskipped\n",
            "out/calc/go/outcome: skipped is followed by the probe's reason",
        ),
        (
            "codes out of order",
            "-- out/calc/go/outcome --\nfailed\ncodes S2 S1\n",
            "out/calc/go/outcome: an outcome's codes are sorted byte by byte, each once, and S1 follows S2",
        ),
        (
            "a detail with a space at its end",
            "-- out/calc/go/outcome --\npassed div-zero \n",
            r#"out/calc/go/outcome: "div-zero " can't be held in an outcome: it is one line, not empty, with no space at either end"#,
        ),
        (
            "a variant's outcome",
            "-- variant/v/out/calc/go/outcome --\npassed \n",
            "variant/v/out/calc/go/outcome: ",
        ),
        (
            "a section twice",
            "-- out/calc/go/outcome --\npassed\n-- out/calc/go/outcome --\npassed\n",
            "out/calc/go/outcome: the section appears twice",
        ),
        (
            "a blank flaws line",
            "-- flaws --\ncircular\n\n",
            "flaws, line 2: the line is blank",
        ),
        (
            "a gap with no text",
            "-- gaps --\ncalc/go Waits on sheets#1.\nevaluate/go\n",
            "gaps, line 2: the line names evaluate/go and has no text",
        ),
        (
            "two gaps for one case",
            "-- gaps --\ncalc/go Waits on sheets#1.\ncalc/go Waits on sheets#2.\n",
            "gaps, line 2: lines 1 and 2 both mark the case of calc/go",
        ),
        (
            "a perturbation's gap with no test",
            "-- gaps --\nperturbation/t/go Waits.\n",
            r#"gaps, line 1: the line names perturbation/t/go, then "Waits.", which is not a test: one is written <name>/<lang>"#,
        ),
        (
            "a perturbation's line in a variant's gaps",
            "-- variant/v/gaps --\nperturbation/t/go calc/go Waits.\n",
            "variant/v/gaps, line 1: the line starts with perturbation/t/go, and a hand-written variant's gaps mark its own cases",
        ),
        (
            "a blank line in a variant's flaws",
            "-- variant/v/flaws --\ncircular\n\n",
            "variant/v/flaws, line 2: the line is blank",
        ),
    ];
    cases(table.iter().map(|&(name, body, want)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            let archive = format!("{HEAD}{body}");
            let c = revisions(&g, &[module(&[]), module(&[("x", &archive)])]);
            fails(
                &g,
                "",
                1,
                &["report", &c[0], &c[1]],
                &[&format!(
                    "hypercase report: testdata/sheet/x.txtar at {}: {want}",
                    c[1]
                )],
            );
        });
        (name.to_owned(), f)
    }));
}

/// The usage the command's doc gives is each command's usage line, after
/// the program's name, in the order the root lists them, so the doc says
/// what the command takes. Go has no such test.
#[test]
fn test_doc_usage() {
    let doc: Vec<&str> = include_str!("main.rs")
        .lines()
        .skip_while(|l| *l != "//! ```text")
        .skip(1)
        .take_while(|l| *l != "//! ```")
        .map(|l| l.strip_prefix("//! ").unwrap_or(l))
        .collect();
    let want: Vec<String> = [
        crate::REPORT.use_line,
        crate::strip::STRIP.use_line,
        crate::VIEW.use_line,
    ]
    .iter()
    .map(|u| format!("hypercase {u}"))
    .collect();
    assert_eq!(doc, want, "the usage in main.rs's doc");
}
