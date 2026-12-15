// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The commands' flags: a parser of a command's line that reads it as the
//! Go implementation reads it, with Go's flag package, and writes the same
//! usage and usage errors, byte for byte. It does what the commands need:
//! string flags, boolean flags, and the flags of strip's own kinds.
//!
//! A flag is `-name` or `--name`. A flag that takes an argument takes it
//! after `=`, as `-root=dir`, or as the next argument, as `-root dir`. A
//! boolean flag takes one only after `=`, as `-frozen=false`, and is set
//! from "true" when given alone. The flags end at the first argument that
//! is no flag, `-` included, and after `--`. `-h` and `-help` ask for the
//! usage.
//!
//! The usage is the command's usage line, then each flag, by name: the flag
//! and the name of its argument, then its usage text on the next line, after
//! four spaces and a tab, or on the same line, after a tab, for a flag of one
//! letter with no argument. A word of the usage text in backquotes names the
//! argument, and is printed in the text without them. Where the text has
//! none, the argument is named by the flag's kind, as `string`, and a
//! boolean flag has none. Every flag of these commands defaults to nothing,
//! or false, so the usage gives no flag's default.

use std::collections::BTreeMap;
use std::io::Write;

use jenny::Error;
use jenny::quote::quote;

/// A flag's value, which the parser sets from the command line.
pub(crate) trait Value {
    /// Sets the value from the flag's argument, or refuses the argument,
    /// saying why.
    fn set(&mut self, arg: &str) -> Result<(), Error>;

    /// Whether the flag is a boolean one, which takes an argument only after
    /// `=`, and is set from "true" when given alone.
    fn is_bool_flag(&self) -> bool {
        false
    }

    /// The name of the flag's argument in the usage, where the flag's usage
    /// text names none in backquotes. A boolean flag's argument has none.
    fn arg_name(&self) -> &'static str {
        "value"
    }
}

/// A string flag: a setting replaces the one before it.
impl Value for String {
    fn set(&mut self, arg: &str) -> Result<(), Error> {
        arg.clone_into(self);
        Ok(())
    }

    fn arg_name(&self) -> &'static str {
        "string"
    }
}

/// A boolean flag: a setting replaces the one before it. Its error, for an
/// argument [`parse_bool`] refuses, is "parse error".
impl Value for bool {
    fn set(&mut self, arg: &str) -> Result<(), Error> {
        *self = parse_bool(arg).map_err(|_| Error::new("parse error"))?;
        Ok(())
    }

    fn is_bool_flag(&self) -> bool {
        true
    }
}

/// The boolean `s` spells: true for 1, t, T, TRUE, true and True, and false
/// for 0, f, F, FALSE, false and False. Anything else is an error that reads
/// `strconv.ParseBool: parsing "s": invalid syntax`, s quoted, as the Go
/// implementation's does.
pub(crate) fn parse_bool(s: &str) -> Result<bool, Error> {
    match s {
        "1" | "t" | "T" | "TRUE" | "true" | "True" => Ok(true),
        "0" | "f" | "F" | "FALSE" | "false" | "False" => Ok(false),
        _ => Err(Error::new(format!(
            "strconv.ParseBool: parsing {}: invalid syntax",
            quote(s)
        ))),
    }
}

/// Why parsing stopped before the flags ended. Either way, the parser has
/// written the usage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// `-h` or `-help` asked for the usage.
    Help,
    /// The command line is a usage error, which the message says.
    Invalid(String),
}

/// A command's flags, which parse its command line, setting the value of
/// each flag it gives.
pub(crate) struct Flags<'a> {
    /// The command's usage line, which the usage starts with.
    usage: &'static str,
    /// Each flag's value and usage text, by its name.
    flags: BTreeMap<&'static str, (&'a mut dyn Value, &'static str)>,
}

impl<'a> Flags<'a> {
    /// A command with no flags yet, whose usage starts with `usage: `, then
    /// `usage`.
    pub(crate) fn new(usage: &'static str) -> Flags<'a> {
        Flags {
            usage,
            flags: BTreeMap::new(),
        }
    }

    /// Declares the flag `-name`, which sets `value`, with the usage text
    /// `usage`.
    pub(crate) fn var(
        &mut self,
        value: &'a mut dyn Value,
        name: &'static str,
        usage: &'static str,
    ) {
        self.flags.insert(name, (value, usage));
    }

    /// Parses the flags at the start of `args`, setting each flag's value,
    /// and returns the arguments after them. A usage error, or `-h`, stops
    /// the parse: the parser writes the error's message on a line of its
    /// own, then the usage, to `out`, whose errors it drops.
    pub(crate) fn parse(
        &mut self,
        args: &[String],
        out: &mut dyn Write,
    ) -> Result<Vec<String>, Stop> {
        let mut rest = args;
        while let Some((arg, after)) = rest.split_first() {
            if arg.len() < 2 || !arg.starts_with('-') {
                break;
            }
            let name = match arg[1..].strip_prefix('-') {
                // -- ends the flags, and is no argument.
                Some("") => {
                    rest = after;
                    break;
                }
                Some(name) => name,
                None => &arg[1..],
            };
            if name.is_empty() || name.starts_with(['-', '=']) {
                return Err(self.fail(out, format!("bad flag syntax: {arg}")));
            }
            rest = after;
            // An `=` after the name's first byte starts the flag's argument.
            let (name, given) = match name.bytes().skip(1).position(|b| b == b'=') {
                Some(i) => (&name[..=i], Some(&name[i + 2..])),
                None => (name, None),
            };
            let Some((value, _)) = self.flags.get_mut(name) else {
                if name == "h" || name == "help" {
                    self.write_usage(out);
                    return Err(Stop::Help);
                }
                return Err(self.fail(out, format!("flag provided but not defined: -{name}")));
            };
            let refused = if value.is_bool_flag() {
                match given {
                    Some(v) => value.set(v).err().map(|err| {
                        format!("invalid boolean value {} for -{name}: {err}", quote(v))
                    }),
                    None => value
                        .set("true")
                        .err()
                        .map(|err| format!("invalid boolean flag {name}: {err}")),
                }
            } else {
                let v = match (given, rest.split_first()) {
                    (Some(v), _) => v,
                    (None, Some((v, after))) => {
                        rest = after;
                        v.as_str()
                    }
                    (None, None) => {
                        return Err(self.fail(out, format!("flag needs an argument: -{name}")));
                    }
                };
                value
                    .set(v)
                    .err()
                    .map(|err| format!("invalid value {} for flag -{name}: {err}", quote(v)))
            };
            if let Some(msg) = refused {
                return Err(self.fail(out, msg));
            }
        }
        Ok(rest.to_vec())
    }

    /// Writes the message of a usage error on a line of its own, then the
    /// usage, and returns the error.
    fn fail(&self, out: &mut dyn Write, msg: String) -> Stop {
        let _ = writeln!(out, "{msg}");
        self.write_usage(out);
        Stop::Invalid(msg)
    }

    /// Writes the usage: the usage line, then each flag, a write for each.
    fn write_usage(&self, out: &mut dyn Write) {
        let _ = writeln!(out, "usage: {}", self.usage);
        for (name, (value, usage)) in &self.flags {
            let (arg, text) = arg_and_text(usage, &**value);
            let mut entry = format!("  -{name}");
            if !arg.is_empty() {
                entry.push(' ');
                entry.push_str(arg);
            }
            // A flag of one letter with no argument has its text on the same
            // line, after a tab.
            entry.push_str(if entry.len() <= 4 { "\t" } else { "\n    \t" });
            entry.push_str(&text.replace('\n', "\n    \t"));
            let _ = writeln!(out, "{entry}");
        }
    }
}

/// The name of a flag's argument and the flag's usage text, as the usage
/// gives them, for the usage text `usage` and the value `value`: the first
/// word in backquotes, and the text without them; or else the name of the
/// value's kind, none for a boolean flag, and the text as it is.
fn arg_and_text(usage: &'static str, value: &dyn Value) -> (&'static str, String) {
    if let Some((before, rest)) = usage.split_once('`')
        && let Some((arg, after)) = rest.split_once('`')
    {
        return (arg, format!("{before}{arg}{after}"));
    }
    let arg = if value.is_bool_flag() {
        ""
    } else {
        value.arg_name()
    };
    (arg, usage.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strip::{Once, OnceBool};
    use crate::{REPORT_USAGE, STRIP_USAGE};

    /// report's usage, as Go's flag package writes it.
    const REPORT: &str = "usage: hypercase report [-root dir] [-text] <a> <b>\n  -root string\n    \tthe corpus root, relative to the current directory\n  -text\n    \twrite the ranked changes as plain text instead of the page\n";

    /// strip's usage, as Go's flag package writes it.
    const STRIP: &str = "usage: hypercase strip [-root dir] [-column name] [-perturbation name] [-frozen]\n  -column name\n    \tstrip only the sections of the column name, at every level\n  -frozen\n    \tstrip frozen cells' sections too\n  -perturbation name\n    \tstrip only the sections under the variant of the perturbation name\n  -root dir\n    \tthe corpus root dir, relative to the current directory or by an absolute path\n";

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| (*a).to_owned()).collect()
    }

    /// What a parse of report's flags returned, wrote and set.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Report {
        res: Result<Vec<String>, Stop>,
        out: String,
        root: String,
        text: bool,
    }

    /// Parses `args` with report's flags, as run_report declares them.
    fn report(args: &[&str]) -> Report {
        let (mut root, mut text, mut out) = (String::new(), false, Vec::new());
        let res = {
            let mut fs = Flags::new(REPORT_USAGE);
            fs.var(
                &mut root,
                "root",
                "the corpus root, relative to the current directory",
            );
            fs.var(
                &mut text,
                "text",
                "write the ranked changes as plain text instead of the page",
            );
            fs.parse(&strings(args), &mut out)
        };
        Report {
            res,
            out: String::from_utf8(out).unwrap(),
            root,
            text,
        }
    }

    /// Each want is what Go's flag package returns, writes and sets, for
    /// the flags of Go's runReport.
    #[test]
    fn report_flags() {
        let ok = |rest: &[&str], root: &str, text: bool| Report {
            res: Ok(strings(rest)),
            out: String::new(),
            root: root.to_owned(),
            text,
        };
        let help = Report {
            res: Err(Stop::Help),
            out: REPORT.to_owned(),
            root: String::new(),
            text: false,
        };
        let bad = |msg: &str| Report {
            res: Err(Stop::Invalid(msg.to_owned())),
            out: format!("{msg}\n{REPORT}"),
            root: String::new(),
            text: false,
        };
        let table: &[(&[&str], Report)] = &[
            (&[], ok(&[], "", false)),
            (&["-h"], help.clone()),
            (&["-help"], help.clone()),
            (&["--h"], help.clone()),
            (&["--help"], help.clone()),
            (&["-h=x"], help.clone()),
            (&["-help=1"], help),
            (
                &["-nope", "a", "b"],
                bad("flag provided but not defined: -nope"),
            ),
            (&["--nope"], bad("flag provided but not defined: -nope")),
            (&["-nope=1"], bad("flag provided but not defined: -nope")),
            (&["-a=b=c"], bad("flag provided but not defined: -a")),
            (&["-é=x"], bad("flag provided but not defined: -é")),
            (&["-root"], bad("flag needs an argument: -root")),
            (&["-root", "x", "a", "b"], ok(&["a", "b"], "x", false)),
            (&["-root=x", "a", "b"], ok(&["a", "b"], "x", false)),
            (&["--root", "x"], ok(&[], "x", false)),
            (&["--root=x"], ok(&[], "x", false)),
            (&["-root", "a", "-root", "b"], ok(&[], "b", false)),
            (&["-root="], ok(&[], "", false)),
            (&["-root", "-text"], ok(&[], "-text", false)),
            (&["-root=a=b", "x"], ok(&["x"], "a=b", false)),
            (&["-text", "a", "b"], ok(&["a", "b"], "", true)),
            (&["-text=false"], ok(&[], "", false)),
            (&["-text", "x"], ok(&["x"], "", true)),
            (&["-text=1"], ok(&[], "", true)),
            (&["-text=T"], ok(&[], "", true)),
            (&["-text", "-text"], ok(&[], "", true)),
            (
                &["-text=x"],
                bad(r#"invalid boolean value "x" for -text: parse error"#),
            ),
            (
                &["-text="],
                bad(r#"invalid boolean value "" for -text: parse error"#),
            ),
            (&["--", "-x", "a"], ok(&["-x", "a"], "", false)),
            (&["a", "-x"], ok(&["a", "-x"], "", false)),
            (&["-", "a"], ok(&["-", "a"], "", false)),
            (&["-", "-text"], ok(&["-", "-text"], "", false)),
            (&["--", "--"], ok(&["--"], "", false)),
            (
                &["-text", "--", "-root", "x"],
                ok(&["-root", "x"], "", true),
            ),
            (&["---x"], bad("bad flag syntax: ---x")),
            (&["-=x"], bad("bad flag syntax: -=x")),
            (&["--=x"], bad("bad flag syntax: --=x")),
            (&["-="], bad("bad flag syntax: -=")),
            (&["--="], bad("bad flag syntax: --=")),
        ];
        for (args, want) in table {
            assert_eq!(&report(args), want, "{args:?}");
        }
    }

    /// What a parse of strip's flags returned and wrote, and the values of
    /// -root, -column, -perturbation and -frozen, each with whether it was
    /// set, and whether -frozen is on.
    #[derive(Debug, PartialEq, Eq)]
    struct Strip {
        res: Result<Vec<String>, Stop>,
        out: String,
        set: [(String, bool); 4],
        on: bool,
    }

    /// Parses `args` with strip's flags, as run_strip declares them.
    fn strip(args: &[&str]) -> Strip {
        let (mut root, mut column, mut perturbation) =
            (Once::default(), Once::default(), Once::default());
        let mut frozen = OnceBool::default();
        let mut out = Vec::new();
        let res = {
            let mut set = Flags::new(STRIP_USAGE);
            set.var(
                &mut root,
                "root",
                "the corpus root `dir`, relative to the current directory or by an absolute path",
            );
            set.var(
                &mut column,
                "column",
                "strip only the sections of the column `name`, at every level",
            );
            set.var(
                &mut perturbation,
                "perturbation",
                "strip only the sections under the variant of the perturbation `name`",
            );
            set.var(&mut frozen, "frozen", "strip frozen cells' sections too");
            set.parse(&strings(args), &mut out)
        };
        let on = frozen.on();
        Strip {
            res,
            out: String::from_utf8(out).unwrap(),
            set: [root, column, perturbation, frozen.0].map(|o| (o.value, o.set)),
            on,
        }
    }

    /// Each want is what Go's flag package returns, writes and sets, for
    /// the flags of Go's runStrip.
    #[test]
    fn strip_flags() {
        let none = || (String::new(), false);
        let given = |v: &str| (v.to_owned(), true);
        let ok = |rest: &[&str], set: [(String, bool); 4], on: bool| Strip {
            res: Ok(strings(rest)),
            out: String::new(),
            set,
            on,
        };
        let bad = |msg: &str, set: [(String, bool); 4]| Strip {
            res: Err(Stop::Invalid(msg.to_owned())),
            out: format!("{msg}\n{STRIP}"),
            set,
            on: false,
        };
        const TWICE: &str = "the flag is given twice, and each flag may be given once";
        let table: Vec<(&[&str], Strip)> = vec![
            (&[], ok(&[], [none(), none(), none(), none()], false)),
            (
                &["-h"],
                Strip {
                    res: Err(Stop::Help),
                    out: STRIP.to_owned(),
                    set: [none(), none(), none(), none()],
                    on: false,
                },
            ),
            (
                &["-column", "evaluate", "-column", "resolve"],
                bad(
                    &format!(r#"invalid value "resolve" for flag -column: {TWICE}"#),
                    [none(), given("evaluate"), none(), none()],
                ),
            ),
            (
                &["-root", ".", "-root", "."],
                bad(
                    &format!(r#"invalid value "." for flag -root: {TWICE}"#),
                    [given("."), none(), none(), none()],
                ),
            ),
            (
                &["-frozen", "-frozen"],
                Strip {
                    on: true,
                    ..bad(
                        &format!("invalid boolean flag frozen: {TWICE}"),
                        [none(), none(), none(), given("true")],
                    )
                },
            ),
            (
                &["-frozen=false", "-frozen"],
                bad(
                    &format!("invalid boolean flag frozen: {TWICE}"),
                    [none(), none(), none(), given("false")],
                ),
            ),
            (
                &["-frozen=x"],
                bad(
                    r#"invalid boolean value "x" for -frozen: strconv.ParseBool: parsing "x": invalid syntax"#,
                    [none(), none(), none(), none()],
                ),
            ),
            (
                &["-frozen="],
                bad(
                    r#"invalid boolean value "" for -frozen: strconv.ParseBool: parsing "": invalid syntax"#,
                    [none(), none(), none(), none()],
                ),
            ),
            (
                &["-frozen=tRUE"],
                bad(
                    r#"invalid boolean value "tRUE" for -frozen: strconv.ParseBool: parsing "tRUE": invalid syntax"#,
                    [none(), none(), none(), none()],
                ),
            ),
            (
                &["-frozen=false"],
                ok(&[], [none(), none(), none(), given("false")], false),
            ),
            (
                &["-frozen=0"],
                ok(&[], [none(), none(), none(), given("0")], false),
            ),
            (
                &["-frozen=TRUE"],
                ok(&[], [none(), none(), none(), given("TRUE")], true),
            ),
            (
                &["-frozen=True"],
                ok(&[], [none(), none(), none(), given("True")], true),
            ),
            (
                &["-root="],
                ok(&[], [given(""), none(), none(), none()], false),
            ),
            (
                &["-column"],
                bad(
                    "flag needs an argument: -column",
                    [none(), none(), none(), none()],
                ),
            ),
            (
                &["-column", "evaluate", "x", "y"],
                ok(
                    &["x", "y"],
                    [none(), given("evaluate"), none(), none()],
                    false,
                ),
            ),
            (
                &["-root", "a b", "-frozen", "-column", "c"],
                ok(&[], [given("a b"), given("c"), none(), given("true")], true),
            ),
        ];
        for (args, want) in table {
            assert_eq!(strip(args), want, "{args:?}");
        }
    }

    /// Each want is what Go's strconv.ParseBool returns.
    #[test]
    fn parse_bools() {
        for (s, want) in [
            ("1", Ok(true)),
            ("t", Ok(true)),
            ("T", Ok(true)),
            ("TRUE", Ok(true)),
            ("true", Ok(true)),
            ("True", Ok(true)),
            ("0", Ok(false)),
            ("f", Ok(false)),
            ("F", Ok(false)),
            ("FALSE", Ok(false)),
            ("false", Ok(false)),
            ("False", Ok(false)),
            (
                "yes",
                Err(r#"strconv.ParseBool: parsing "yes": invalid syntax"#),
            ),
            ("", Err(r#"strconv.ParseBool: parsing "": invalid syntax"#)),
            (
                "a\"\n",
                Err(r#"strconv.ParseBool: parsing "a\"\n": invalid syntax"#),
            ),
        ] {
            let got = parse_bool(s).map_err(|e| e.to_string());
            assert_eq!(got, want.map_err(str::to_owned), "{s:?}");
        }
    }
}
