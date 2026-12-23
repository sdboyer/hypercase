// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The command line's format: how the Go implementation's command line,
//! which is built on the cobra and pflag packages, reads a command line,
//! and the help, usage and errors it writes, byte for byte. It reads and
//! writes what hypercase's tree of commands needs: a root that runs
//! nothing, the commands under it, and cobra's help command beside them.
//!
//! # Reading a command line
//!
//! The words up to the first that names a command are the root's flags.
//! The root takes `-h` and `--help` alone. The command is the first word
//! that is no flag and no flag's value, before `--`; a word that names no
//! command is refused, with the commands whose names are near it. The
//! words around the command's name are its flags, then its arguments.
//!
//! A command's flags end at its first argument, at `--`, which is no argument,
//! or at `-` or an empty word, which are; the command can tell whether `--`
//! ended them. A flag is `--name`, with its value after `=`, as `--root=dir`,
//! or as the next word, as `--root dir`. A boolean flag takes a value only
//! after `=`, and is true given alone. `-h` is the help flag's shorthand, and
//! is read as pflag reads a run of shorthands: `-hx` is `-h`, then `-x`. Every
//! command takes the help flag, which asks for its help, as long as every flag
//! parses. A word that starts with `-test.` is a go test flag, which pflag
//! passes over, as it does here. A string flag given twice takes the second
//! value, and so does an int or a boolean flag; a flag that may be given once
//! refuses a second, and a string array flag takes each value given, in turn.
//!
//! # Help and usage
//!
//! A command's help is its description, then its usage. Its usage is its
//! use line, the commands under it with their descriptions, and its flags,
//! sorted by name, each with the name of its value, its description and
//! its default, where that isn't the type's zero value.
//!
//! # Values
//!
//! An int flag's value is read as `strconv.ParseInt` reads it in base 0,
//! with 64 bits, and a boolean flag's as `strconv.ParseBool` does; a value
//! either refuses is a usage error that quotes strconv's own error.

use jenny::quote::quote;

/// A flag a command declares, besides the help flag, which every command
/// takes. Go: a flag of the command's pflag.FlagSet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flag {
    /// The flag's name, which `--` comes before.
    pub(crate) name: &'static str,
    /// What the flag sets. A word in backquotes names the flag's value in
    /// the help, which shows it without them.
    pub(crate) usage: &'static str,
    /// What values the flag takes.
    pub(crate) kind: Kind,
}

/// What values a flag takes, and how the help names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Any value, the default given. Go: pflag's String.
    String(&'static str),
    /// A number, as `strconv.ParseInt` reads it in base 0 with 64 bits, the
    /// default given. Go: pflag's Int.
    Int(i64),
    /// A boolean, false unless given; given alone, true. Go: pflag's Bool.
    Bool,
    /// Any value, given at most once, and empty unless given. Go: strip's
    /// once.
    Once,
    /// A boolean, given at most once, and false unless given; given alone,
    /// true. Go: strip's onceBool.
    OnceBool,
    /// Any values, each given in turn, and none unless given. Go: pflag's
    /// StringArray.
    StringArray,
}

impl Kind {
    /// The name of the value's type, which the help gives a flag's value
    /// where its usage names none. Go: Value.Type.
    fn type_name(self) -> &'static str {
        match self {
            Kind::String(_) | Kind::Once => "string",
            Kind::Int(_) => "int",
            Kind::Bool | Kind::OnceBool => "bool",
            Kind::StringArray => "stringArray",
        }
    }

    /// Whether the flag is boolean, and so true given alone. Go: a flag
    /// whose NoOptDefVal is "true".
    fn is_bool(self) -> bool {
        matches!(self, Kind::Bool | Kind::OnceBool)
    }

    /// The default the help gives, where it gives one: none where the
    /// default is the type's zero value. Go: the part of FlagUsages that
    /// defaultIsZeroValue decides.
    fn default_text(self) -> Option<String> {
        match self {
            Kind::String(d) if !d.is_empty() => Some(format!(" (default {})", quote(d))),
            Kind::Int(n) if n != 0 => Some(format!(" (default {n})")),
            _ => None,
        }
    }
}

/// A flag of a command as it reads it: one it declares, or its help flag.
#[derive(Clone, Debug)]
struct Spec {
    name: &'static str,
    /// The flag's shorthand, which `-` comes before: `h` for the help
    /// flag, and none for any other.
    shorthand: Option<u8>,
    usage: String,
    kind: Kind,
}

/// The root of the tree, which runs nothing, and only writes its help or
/// usage. Go: the root cobra.Command, which has no Run.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Root {
    /// The root's name, then what it takes. Go: Use.
    pub(crate) use_line: &'static str,
    /// What the command does. Go: Short.
    pub(crate) short: &'static str,
}

/// A check of a command's line, after its flags parsed and before it
/// runs: its flags' values and its arguments. Go: a command's Args.
pub(crate) type Check<R> = fn(&Tree<R>, Cmd, &Parsed) -> Result<(), Refusal>;

/// A command under the root. Go: a cobra.Command that runs with RunE.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Command<R> {
    /// The command's name, then what it takes. Go: Use.
    pub(crate) use_line: &'static str,
    /// What the command does. Go: Short.
    pub(crate) short: &'static str,
    /// The flags it declares.
    pub(crate) flags: &'static [Flag],
    /// The check of its line. Every command has one, as each of Go's has
    /// an Args, without which cobra takes any arguments.
    pub(crate) args: Check<R>,
    /// What runs the command, which the tree hands back to its caller.
    pub(crate) run: R,
}

/// A command of the tree: its root, one under it, or the help command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cmd(usize);

impl Cmd {
    /// The root.
    pub(crate) const ROOT: Cmd = Cmd(0);
}

/// Why a command line is refused, a usage error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// What a command's own check finds wrong with its line, the whole of
    /// it, which the command's use line follows. Go: hypercase's
    /// usageError.
    Usage(String),
    /// What cobra or pflag finds wrong with the line, or a check finds and
    /// words as they do, which the command's path comes before, and its
    /// usage after.
    Error(String),
}

/// What a command line comes to. Go: what cobra's ExecuteC does with it.
#[derive(Debug)]
pub(crate) enum Executed<R> {
    /// The line asks for the command's help.
    Help(Cmd),
    /// The line is refused, by the command given.
    Refused(Cmd, Refusal),
    /// The command runs, with its flags and arguments.
    Run(Cmd, R, Parsed),
}

/// A command of the tree, as the tree reads and describes it.
#[derive(Debug)]
struct Node<R> {
    /// The first word of its use line.
    name: &'static str,
    use_line: &'static str,
    short: &'static str,
    /// What the help gives before the usage, where it isn't `short`.
    long: String,
    /// Its flags, its help flag among them, sorted by name.
    flags: Vec<Spec>,
    /// Its check, which only the root lacks.
    args: Option<Check<R>>,
    /// What runs it: none for the root and the help command, which only
    /// write help.
    run: Option<R>,
}

/// The tree of commands: the root, and the commands under it, cobra's help
/// command among them. Go: the root cobra.Command, as hypercase sets it
/// up.
#[derive(Debug)]
pub(crate) struct Tree<R> {
    /// The root, then the commands under it, sorted by name.
    nodes: Vec<Node<R>>,
}

/// The name the help gives commands' names padded to, at least. Go:
/// minNamePadding.
const MIN_NAME_PADDING: usize = 11;

/// The distance from a word to a command's name, at most, at which the
/// command is suggested for it. Go: SuggestionsMinimumDistance's default.
const SUGGESTION_DISTANCE: usize = 2;

impl<R: Copy> Tree<R> {
    /// The tree of `root` and `commands` under it, with cobra's help
    /// command, whose topics `help` checks, and every command's help flag.
    pub(crate) fn new(root: Root, commands: &[Command<R>], help: Check<R>) -> Tree<R> {
        let root_name = first_word(root.use_line);
        let mut nodes = vec![Node {
            name: root_name,
            use_line: root.use_line,
            short: root.short,
            long: String::new(),
            flags: Vec::new(),
            args: None,
            run: None,
        }];
        for c in commands {
            nodes.push(Node {
                name: first_word(c.use_line),
                use_line: c.use_line,
                short: c.short,
                long: String::new(),
                flags: c
                    .flags
                    .iter()
                    .map(|f| Spec {
                        name: f.name,
                        shorthand: None,
                        usage: f.usage.to_owned(),
                        kind: f.kind,
                    })
                    .collect(),
                args: Some(c.args),
                run: Some(c.run),
            });
        }
        nodes.push(Node {
            name: "help",
            use_line: "help [command]",
            short: "Help about any command",
            long: format!(
                "Help provides help for any command in the application.\nSimply type {root_name} help [path to command] for full details."
            ),
            flags: Vec::new(),
            args: Some(help),
            run: None,
        });
        nodes[1..].sort_by_key(|n| n.name);
        for n in &mut nodes {
            n.flags.push(Spec {
                name: "help",
                shorthand: Some(b'h'),
                usage: format!("help for {}", n.name),
                kind: Kind::Bool,
            });
            n.flags.sort_by_key(|f| f.name);
        }
        Tree { nodes }
    }

    /// Every command of the tree: the root, then the commands under it, by
    /// name.
    #[cfg(test)]
    pub(crate) fn commands(&self) -> impl Iterator<Item = Cmd> {
        (0..self.nodes.len()).map(Cmd)
    }

    /// The commands under `cmd`.
    fn children(&self, cmd: Cmd) -> impl Iterator<Item = Cmd> {
        let n = if cmd == Cmd::ROOT {
            self.nodes.len()
        } else {
            0
        };
        (1..n).map(Cmd)
    }

    /// Whether `cmd` has commands under it. Go: HasSubCommands.
    pub(crate) fn has_subcommands(&self, cmd: Cmd) -> bool {
        self.children(cmd).next().is_some()
    }

    /// Whether `cmd` is cobra's help command.
    pub(crate) fn is_help(&self, cmd: Cmd) -> bool {
        cmd != Cmd::ROOT && self.nodes[cmd.0].run.is_none()
    }

    /// The names of the flags of `cmd`, the help flag among them, each with
    /// its shorthand, by name.
    #[cfg(test)]
    pub(crate) fn flags(&self, cmd: Cmd) -> impl Iterator<Item = (&'static str, Option<char>)> {
        self.nodes[cmd.0]
            .flags
            .iter()
            .map(|f| (f.name, f.shorthand.map(char::from)))
    }

    /// The words that name `cmd` from the root's name. Go: CommandPath.
    pub(crate) fn path(&self, cmd: Cmd) -> String {
        let root = self.nodes[0].name;
        if cmd == Cmd::ROOT {
            return root.to_owned();
        }
        format!("{root} {}", self.nodes[cmd.0].name)
    }

    /// The use line of `cmd`, after the path of the command above it. Go:
    /// UseLine, with DisableFlagsInUseLine.
    pub(crate) fn use_line(&self, cmd: Cmd) -> String {
        let use_line = self.nodes[cmd.0].use_line;
        if cmd == Cmd::ROOT {
            return use_line.to_owned();
        }
        format!("{} {use_line}", self.path(Cmd::ROOT))
    }

    /// The usage of `cmd`. Go: UsageString, cobra's default usage
    /// template.
    pub(crate) fn usage(&self, cmd: Cmd) -> String {
        let node = &self.nodes[cmd.0];
        let mut out = String::from("Usage:");
        if node.run.is_some() || self.is_help(cmd) {
            out.push_str(&format!("\n  {}", self.use_line(cmd)));
        }
        let subs = self.has_subcommands(cmd);
        if subs {
            out.push_str(&format!("\n  {} [command]", self.path(cmd)));
            out.push_str("\n\nAvailable Commands:");
            let pad = self
                .children(cmd)
                .map(|c| self.nodes[c.0].name.len())
                .fold(MIN_NAME_PADDING, usize::max);
            for c in self.children(cmd) {
                let sub = &self.nodes[c.0];
                out.push_str(&format!("\n  {:<pad$} {}", sub.name, sub.short));
            }
        }
        out.push_str("\n\nFlags:\n");
        out.push_str(flag_usages(&node.flags).trim_end());
        if subs {
            out.push_str(&format!(
                "\n\nUse \"{} [command] --help\" for more information about a command.",
                self.path(cmd)
            ));
        }
        out.push('\n');
        out
    }

    /// The help of `cmd`: its description, then its usage. Go: cobra's
    /// default help template.
    pub(crate) fn help(&self, cmd: Cmd) -> String {
        let node = &self.nodes[cmd.0];
        let about = if node.long.is_empty() {
            node.short
        } else {
            &node.long
        };
        let about = about.trim_end();
        let mut out = String::new();
        if !about.is_empty() {
            out.push_str(about);
            out.push_str("\n\n");
        }
        out.push_str(&self.usage(cmd));
        out
    }

    /// The command that `args` names from the root, the words for it,
    /// `args` without the command's name, and, for a line that reaches the
    /// root with words that name no command, the refusal of them. Go: Find.
    pub(crate) fn find(&self, args: &[String]) -> (Cmd, Vec<String>, Result<(), Refusal>) {
        let mut cmd = Cmd::ROOT;
        let mut rest = args.to_vec();
        while let Some(next) = self.strip_flags(cmd, &rest).into_iter().next() {
            let Some(sub) = self.children(cmd).find(|&c| self.nodes[c.0].name == next) else {
                break;
            };
            rest = self.args_minus_first(cmd, &rest, &next);
            cmd = sub;
        }
        // Only the root has no check, where cobra refuses words that name
        // no command. Go: legacyArgs.
        let words = self.strip_flags(cmd, &rest);
        let found = match words.first() {
            Some(word) if self.nodes[cmd.0].args.is_none() && self.has_subcommands(cmd) => {
                Err(Refusal::Error(format!(
                    "unknown command {} for {}{}",
                    quote(word),
                    quote(&self.path(cmd)),
                    self.suggestions(cmd, word)
                )))
            }
            _ => Ok(()),
        };
        (cmd, rest, found)
    }

    /// The commands under `cmd` whose names are near `typed`, as the lines
    /// that end the refusal of it: those within two edits of it, ignoring
    /// case, and those whose names start with it. Go: findSuggestions.
    fn suggestions(&self, cmd: Cmd, typed: &str) -> String {
        let typed_lower = go_lower(typed);
        let mut out = String::new();
        for c in self.children(cmd) {
            if self.is_help(c) {
                continue;
            }
            let name = self.nodes[c.0].name;
            let name_lower = go_lower(name);
            if distance(&typed_lower, &name_lower) <= SUGGESTION_DISTANCE
                || name_lower.starts_with(&typed_lower)
            {
                if out.is_empty() {
                    out.push_str("\n\nDid you mean this?\n");
                }
                out.push_str(&format!("\t{name}\n"));
            }
        }
        out
    }

    /// The words of `args` that are no flag and no flag's value, before
    /// `--`, as cobra tells them with the flags of `cmd`: a flag `--name`
    /// or `-x` with no `=`, which isn't boolean, takes the word after it,
    /// and where only one word follows it, cobra stops looking. Go:
    /// stripFlags.
    fn strip_flags(&self, cmd: Cmd, args: &[String]) -> Vec<String> {
        let mut words = Vec::new();
        let mut rest = args;
        while let Some((s, after)) = rest.split_first() {
            rest = after;
            if s == "--" {
                break;
            }
            if self.takes_next(cmd, s) {
                if rest.len() <= 1 {
                    break;
                }
                rest = &rest[1..];
                continue;
            }
            if !s.is_empty() && !s.starts_with('-') {
                words.push(s.clone());
            }
        }
        words
    }

    /// `args` without the first word that is `x`, and no flag or flag's
    /// value, before `--`, as cobra tells them with the flags of `cmd`. Go:
    /// argsMinusFirstX.
    fn args_minus_first(&self, cmd: Cmd, args: &[String], x: &str) -> Vec<String> {
        let mut pos = 0;
        while pos < args.len() {
            let s = &args[pos];
            if s == "--" {
                break;
            }
            if self.takes_next(cmd, s) {
                pos += 2;
                continue;
            }
            if !s.starts_with('-') && s == x {
                let mut out = args[..pos].to_vec();
                out.extend_from_slice(&args[pos + 1..]);
                return out;
            }
            pos += 1;
        }
        args.to_vec()
    }

    /// Whether cobra, finding a command, takes the word after `s` as the
    /// value of the flag `s` is: a long flag, or a one-letter shorthand,
    /// with no `=`, that `cmd` doesn't declare boolean. Go: the cases of
    /// stripFlags and argsMinusFirstX that skip a word.
    fn takes_next(&self, cmd: Cmd, s: &str) -> bool {
        if s.contains('=') {
            return false;
        }
        let flags = &self.nodes[cmd.0].flags;
        if let Some(name) = s.strip_prefix("--") {
            return !flags.iter().any(|f| f.name == name && f.kind.is_bool());
        }
        let b = s.as_bytes();
        b.len() == 2
            && b[0] == b'-'
            && !flags
                .iter()
                .any(|f| f.shorthand == Some(b[1]) && f.kind.is_bool())
    }

    /// Reads the flags of `cmd` at the start of `args`, setting each flag it
    /// gives, and returns their values and the arguments after them. Go:
    /// ParseFlags, with the flag set's interspersed off.
    pub(crate) fn parse_flags(&self, cmd: Cmd, args: &[String]) -> Result<Parsed, Refusal> {
        let specs = &self.nodes[cmd.0].flags;
        let mut parsed = Parsed {
            flags: specs.iter().map(|f| (f.name, f.kind, Vec::new())).collect(),
            args: Vec::new(),
            after_dash: false,
        };
        let mut rest = args;
        while let Some((s, after)) = rest.split_first() {
            if s.len() < 2 || !s.starts_with('-') {
                parsed.args = rest.to_vec();
                return Ok(parsed);
            }
            rest = after;
            let Some(long) = s.strip_prefix("--") else {
                parse_shorthands(specs, &mut parsed, &s[1..], &mut rest)?;
                continue;
            };
            if long.is_empty() {
                parsed.args = rest.to_vec();
                parsed.after_dash = true;
                return Ok(parsed);
            }
            if long.starts_with(['-', '=']) {
                return Err(Refusal::Error(format!("bad flag syntax: {s}")));
            }
            let (name, given) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (long, None),
            };
            let Some(i) = specs.iter().position(|f| f.name == name) else {
                return Err(Refusal::Error(format!("unknown flag: --{name}")));
            };
            let value = match given {
                Some(v) => v,
                None if specs[i].kind.is_bool() => "true",
                None => match rest.split_first() {
                    Some((v, after)) => {
                        rest = after;
                        v
                    }
                    None => {
                        return Err(Refusal::Error(format!("flag needs an argument: --{name}")));
                    }
                },
            };
            set(&specs[i], &mut parsed.flags[i].2, value)?;
        }
        Ok(parsed)
    }

    /// What the command line `args` comes to: the command it names, read
    /// with its flags, asking for its help or refused by its check, or
    /// else run. The help command's line comes to the help of the command
    /// it names. Go: ExecuteC, then cobra's execute of the command found.
    pub(crate) fn execute(&self, args: &[String]) -> Executed<R> {
        let (cmd, rest, found) = self.find(args);
        if let Err(r) = found {
            return Executed::Refused(cmd, r);
        }
        let parsed = match self.parse_flags(cmd, &rest) {
            Ok(p) => p,
            Err(r) => return Executed::Refused(cmd, r),
        };
        let node = &self.nodes[cmd.0];
        let Some(check) = node.args else {
            // The root runs nothing, and writes its help.
            return Executed::Help(cmd);
        };
        if parsed.bool("help") {
            return Executed::Help(cmd);
        }
        if let Err(r) = check(self, cmd, &parsed) {
            return Executed::Refused(cmd, r);
        }
        match node.run {
            Some(run) => Executed::Run(cmd, run, parsed),
            // The help command's check has refused a topic that names no
            // command.
            None => Executed::Help(self.find(&parsed.args).0),
        }
    }
}

/// Reads a run of shorthands, `shorthands` after `-`, taking a flag's
/// value from `rest` where the run ends with one that needs a value. A run
/// that starts with `test.` is a go test flag, which pflag passes over. Go:
/// parseShortArg.
fn parse_shorthands(
    specs: &[Spec],
    parsed: &mut Parsed,
    shorthands: &str,
    rest: &mut &[String],
) -> Result<(), Refusal> {
    let mut run = shorthands;
    while !run.is_empty() {
        if run.starts_with("test.") {
            return Ok(());
        }
        let c = run.as_bytes()[0];
        let Some(i) = specs.iter().position(|f| f.shorthand == Some(c)) else {
            return Err(Refusal::Error(format!(
                "unknown shorthand flag: {} in -{run}",
                quote_rune(shorthand_rune(c))
            )));
        };
        // A shorthand is ASCII, so the run's bytes after it are a str.
        let after = &run[1..];
        let value = if let Some(v) = after.strip_prefix('=').filter(|v| !v.is_empty()) {
            run = "";
            v
        } else if specs[i].kind.is_bool() {
            run = after;
            "true"
        } else if !after.is_empty() {
            run = "";
            after
        } else if let Some((v, more)) = rest.split_first() {
            *rest = more;
            run = "";
            v
        } else {
            return Err(Refusal::Error(format!(
                "flag needs an argument: {} in -{run}",
                quote_rune(char::from(c))
            )));
        };
        set(&specs[i], &mut parsed.flags[i].2, value)?;
    }
    Ok(())
}

/// The rune pflag names a shorthand it doesn't know by, for its first
/// byte, `c`: Go converts the byte to a string, as the code point of its
/// value, and names that string's first byte, so that a byte of a
/// character past ASCII is named as one of U+00C2 or U+00C3.
fn shorthand_rune(c: u8) -> char {
    match c {
        0..=0x7f => char::from(c),
        0x80..=0xbf => '\u{c2}',
        _ => '\u{c3}',
    }
}

/// Sets a flag's value, `values` the values given so far, from the value
/// given, or refuses it as pflag words it. Go: FlagSet.Set, and the Set of
/// each value's type.
fn set(spec: &Spec, values: &mut Vec<String>, given: &str) -> Result<(), Refusal> {
    let refused = match spec.kind {
        Kind::String(_) | Kind::StringArray => None,
        Kind::Int(_) => parse_int(given).err(),
        Kind::Bool => parse_bool(given).err(),
        Kind::Once => (!values.is_empty()).then(|| GIVEN_TWICE.to_owned()),
        Kind::OnceBool => parse_bool(given)
            .err()
            .or_else(|| (!values.is_empty()).then(|| GIVEN_TWICE.to_owned())),
    };
    match refused {
        // hypercase words a flag given twice with the flag's name, where
        // pflag would quote the value given the second time.
        Some(cause) if cause == GIVEN_TWICE => {
            Err(Refusal::Error(format!("--{} {GIVEN_TWICE}", spec.name)))
        }
        Some(cause) => {
            let name = match spec.shorthand {
                Some(c) => format!("-{}, --{}", char::from(c), spec.name),
                None => format!("--{}", spec.name),
            };
            Err(Refusal::Error(format!(
                "invalid argument {} for {} flag: {cause}",
                quote(given),
                quote(&name)
            )))
        }
        None => {
            values.push(given.to_owned());
            Ok(())
        }
    }
}

/// The refusal of a flag given a second time, after the flag. Go:
/// errGivenTwice.
const GIVEN_TWICE: &str = "is given twice, and each flag may be given once";

/// A command's flags' values, as its line set them, and its arguments.
/// Go: the command's pflag.FlagSet once parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Parsed {
    /// Each flag's name, kind and the values given, in turn.
    flags: Vec<(&'static str, Kind, Vec<String>)>,
    /// The arguments after the flags.
    pub(crate) args: Vec<String>,
    /// `--` ended the flags, so that the arguments follow it. Go:
    /// ArgsLenAtDash, which is 0 then, as the flags end at the first
    /// argument, and -1 otherwise.
    pub(crate) after_dash: bool,
}

impl Parsed {
    /// The flag `name`, which the command declares, and the values given.
    fn values(&self, name: &str) -> (Kind, &[String]) {
        let (_, kind, values) = self
            .flags
            .iter()
            .find(|(n, _, _)| *n == name)
            .unwrap_or_else(|| panic!("no flag --{name}"));
        (*kind, values)
    }

    /// The flag `name`, which the command declares, and the value given
    /// last, if any.
    fn flag(&self, name: &str) -> (Kind, Option<&str>) {
        let (kind, values) = self.values(name);
        (kind, values.last().map(String::as_str))
    }

    /// Whether the line gave the flag `name`. Go: Changed.
    pub(crate) fn changed(&self, name: &str) -> bool {
        self.flag(name).1.is_some()
    }

    /// The value of the string flag `name`.
    pub(crate) fn string(&self, name: &str) -> String {
        match self.flag(name) {
            (_, Some(v)) => v.to_owned(),
            (Kind::String(d), None) => d.to_owned(),
            _ => String::new(),
        }
    }

    /// The value of the boolean flag `name`.
    pub(crate) fn bool(&self, name: &str) -> bool {
        self.flag(name)
            .1
            .is_some_and(|v| parse_bool(v).unwrap_or(false))
    }

    /// The values of the string array flag `name`, each given in turn.
    pub(crate) fn strings(&self, name: &str) -> &[String] {
        self.values(name).1
    }

    /// The value of the number flag `name`. A value given is one [`set`]
    /// took, so it parses.
    pub(crate) fn int(&self, name: &str) -> i64 {
        match self.flag(name) {
            (_, Some(v)) => parse_int(v).expect("set took the value"),
            (Kind::Int(d), None) => d,
            _ => 0,
        }
    }
}

/// The help's lines of `flags`, one for each, by name: the flag, its
/// shorthand before it, and the name of its value, then its usage, at the
/// same place on every line, and its default, where the help gives one.
/// Go: FlagUsages.
fn flag_usages(flags: &[Spec]) -> String {
    let mut lines = Vec::new();
    for f in flags {
        let mut line = match f.shorthand {
            Some(c) => format!("  -{}, --{}", char::from(c), f.name),
            None => format!("      --{}", f.name),
        };
        let (varname, usage) = unquote_usage(f);
        if !varname.is_empty() {
            line.push(' ');
            line.push_str(&varname);
        }
        let mut text = usage;
        if let Some(d) = f.kind.default_text() {
            text.push_str(&d);
        }
        lines.push((line, text));
    }
    // pflag lines the usages up one character past the longest flag's end,
    // and then a space more.
    let width = lines.iter().map(|(l, _)| l.len() + 1).max().unwrap_or(0);
    let indent = " ".repeat(width + 2);
    let mut out = String::new();
    for (line, text) in lines {
        let pad = " ".repeat(width - line.len());
        let text = text.replace('\n', &format!("\n{indent}"));
        out.push_str(&format!("{line} {pad} {text}\n"));
    }
    out
}

/// The name of a flag's value, and its usage: the first word in
/// backquotes, and the usage without them; or else the name of the
/// value's type, none for a boolean, and the usage as it is. Go:
/// UnquoteUsage.
fn unquote_usage(f: &Spec) -> (String, String) {
    if let Some((before, rest)) = f.usage.split_once('`')
        && let Some((name, after)) = rest.split_once('`')
    {
        return (name.to_owned(), format!("{before}{name}{after}"));
    }
    let name = match f.kind.type_name() {
        "bool" => "",
        t => t,
    };
    (name.to_owned(), f.usage.clone())
}

/// The first word of a use line, the command's name. Go: Name.
fn first_word(use_line: &'static str) -> &'static str {
    use_line.split(' ').next().unwrap_or(use_line)
}

/// `s` in lower case, a character at a time, as Go's `strings.ToLower`
/// writes it: each character's own lower case, where Rust's lower case of
/// U+0130 is two characters, and Go's one. A character whose case Unicode
/// gave after the version Rust's tables are of keeps its case here.
fn go_lower(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{130}' => 'i',
            c => c.to_lowercase().next().unwrap_or(c),
        })
        .collect()
}

/// The Levenshtein distance between `s` and `t`, counted in bytes. Go:
/// cobra's ld, with its case already ignored.
fn distance(s: &str, t: &str) -> usize {
    let (s, t) = (s.as_bytes(), t.as_bytes());
    let mut prev: Vec<usize> = (0..=s.len()).collect();
    for j in 1..=t.len() {
        let mut cur = vec![j; s.len() + 1];
        for i in 1..=s.len() {
            cur[i] = if s[i - 1] == t[j - 1] {
                prev[i - 1]
            } else {
                1 + prev[i].min(cur[i - 1]).min(prev[i - 1])
            };
        }
        prev = cur;
    }
    prev[s.len()]
}

/// `c` in single quotes, as Go's `strconv.QuoteRune` writes it, `%q` of a
/// rune: as [`quote`] writes it in a string, but for the quotes, so that
/// `'` is escaped and `"` isn't.
fn quote_rune(c: char) -> String {
    match c {
        '\'' => r"'\''".to_owned(),
        '"' => "'\"'".to_owned(),
        _ => {
            let q = quote(c.encode_utf8(&mut [0; 4]));
            format!("'{}'", &q[1..q.len() - 1])
        }
    }
}

/// The boolean `s` spells: true for 1, t, T, TRUE, true and True, and false
/// for 0, f, F, FALSE, false and False. Anything else is an error that reads
/// `strconv.ParseBool: parsing "s": invalid syntax`, s quoted. Go:
/// strconv.ParseBool.
pub(crate) fn parse_bool(s: &str) -> Result<bool, String> {
    match s {
        "1" | "t" | "T" | "TRUE" | "true" | "True" => Ok(true),
        "0" | "f" | "F" | "FALSE" | "false" | "False" => Ok(false),
        _ => Err(num_error("ParseBool", s, SYNTAX)),
    }
}

/// strconv's error for a value of no number's form. Go: ErrSyntax.
const SYNTAX: &str = "invalid syntax";

/// strconv's error for a number that doesn't fit the type. Go: ErrRange.
const RANGE: &str = "value out of range";

/// strconv's error for parsing `s` with the function `func`. Go:
/// NumError.Error.
fn num_error(func: &str, s: &str, err: &str) -> String {
    format!("strconv.{func}: parsing {}: {err}", quote(s))
}

/// The number `s` spells, as Go's `strconv.ParseInt(s, 0, 64)` reads it:
/// an optional sign, then digits in base 10, or after `0b` in base 2,
/// after `0o` or `0` in base 8, or after `0x` in base 16, the prefix's
/// letter and the digits in either case, with underscores between digits,
/// or between the prefix and a digit. A number past 64 bits is an error
/// of its range; anything else that isn't one is an error of syntax.
pub(crate) fn parse_int(s: &str) -> Result<i64, String> {
    let error = |err| num_error("ParseInt", s, err);
    let (neg, digits) = match s.as_bytes().first() {
        None => return Err(error(SYNTAX)),
        Some(b'+') => (false, &s[1..]),
        Some(b'-') => (true, &s[1..]),
        Some(_) => (false, s),
    };
    let un = match parse_uint(digits) {
        Ok(n) => n,
        Err(Range) => u64::MAX,
        Err(Syntax) => return Err(error(SYNTAX)),
    };
    const CUTOFF: u64 = 1 << 63;
    if (!neg && un >= CUTOFF) || (neg && un > CUTOFF) {
        return Err(error(RANGE));
    }
    // un is at most 2^63 here, which as an i64 wraps to its least value,
    // the negative number it spells.
    let n = un as i64;
    Ok(if neg { n.wrapping_neg() } else { n })
}

/// Why [`parse_uint`] refused its digits.
enum UintError {
    Syntax,
    Range,
}
use UintError::{Range, Syntax};

/// The number `s` spells without a sign, as Go's `strconv.ParseUint(s, 0,
/// 64)` reads it. It stops at the first digit that takes the number past
/// 64 bits, whatever follows. Go: ParseUint.
fn parse_uint(s: &str) -> Result<u64, UintError> {
    let b = s.as_bytes();
    if b.is_empty() {
        return Err(Syntax);
    }
    let lower = |c: u8| c | (b'x' - b'X');
    let (base, digits): (u64, &[u8]) = match b {
        [b'0', p, _, ..] if lower(*p) == b'b' => (2, &b[2..]),
        [b'0', p, _, ..] if lower(*p) == b'o' => (8, &b[2..]),
        [b'0', p, _, ..] if lower(*p) == b'x' => (16, &b[2..]),
        [b'0', ..] => (8, &b[1..]),
        _ => (10, b),
    };
    let cutoff = u64::MAX / base + 1;
    let mut underscores = false;
    let mut n: u64 = 0;
    for &c in digits {
        let d = match c {
            b'_' => {
                underscores = true;
                continue;
            }
            b'0'..=b'9' => c - b'0',
            _ if lower(c).is_ascii_lowercase() => lower(c) - b'a' + 10,
            _ => return Err(Syntax),
        };
        if u64::from(d) >= base {
            return Err(Syntax);
        }
        if n >= cutoff {
            return Err(Range);
        }
        n = n
            .checked_mul(base)
            .and_then(|n| n.checked_add(u64::from(d)))
            .ok_or(Range)?;
    }
    if underscores && !underscore_ok(b) {
        return Err(Syntax);
    }
    Ok(n)
}

/// Whether the underscores in `s` are each between digits, or between a
/// base prefix and a digit. Go: underscoreOK.
fn underscore_ok(s: &[u8]) -> bool {
    let lower = |c: u8| c | (b'x' - b'X');
    let s = match s.first() {
        Some(b'-' | b'+') => &s[1..],
        _ => s,
    };
    // What came last: the start, a digit or prefix, an underscore, or
    // anything else.
    #[derive(PartialEq)]
    enum Saw {
        Start,
        Digit,
        Underscore,
        Other,
    }
    let mut saw = Saw::Start;
    let mut i = 0;
    let mut hex = false;
    if s.len() >= 2 && s[0] == b'0' && matches!(lower(s[1]), b'b' | b'o' | b'x') {
        i = 2;
        saw = Saw::Digit;
        hex = lower(s[1]) == b'x';
    }
    for &c in &s[i..] {
        if c.is_ascii_digit() || (hex && (b'a'..=b'f').contains(&lower(c))) {
            saw = Saw::Digit;
            continue;
        }
        if c == b'_' {
            if saw != Saw::Digit {
                return false;
            }
            saw = Saw::Underscore;
            continue;
        }
        if saw == Saw::Underscore {
            return false;
        }
        saw = Saw::Other;
    }
    saw != Saw::Underscore
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each want is what Go's strconv.ParseInt(s, 0, 64) returns.
    #[test]
    fn parse_ints() {
        let table: &[(&str, Result<i64, &str>)] = &[
            ("0", Ok(0)),
            ("1", Ok(1)),
            ("-1", Ok(-1)),
            ("+5", Ok(5)),
            ("60000", Ok(60000)),
            ("0x1F", Ok(31)),
            ("0X1f", Ok(31)),
            ("0o17", Ok(15)),
            ("0O17", Ok(15)),
            ("017", Ok(15)),
            ("0b101", Ok(5)),
            ("0B11", Ok(3)),
            ("1_000", Ok(1000)),
            (
                "_1",
                Err(r#"strconv.ParseInt: parsing "_1": invalid syntax"#),
            ),
            (
                "1_",
                Err(r#"strconv.ParseInt: parsing "1_": invalid syntax"#),
            ),
            (
                "1__0",
                Err(r#"strconv.ParseInt: parsing "1__0": invalid syntax"#),
            ),
            ("0x_1", Ok(1)),
            ("0_1", Ok(1)),
            (
                "0b",
                Err(r#"strconv.ParseInt: parsing "0b": invalid syntax"#),
            ),
            (
                "0x",
                Err(r#"strconv.ParseInt: parsing "0x": invalid syntax"#),
            ),
            (
                "0o",
                Err(r#"strconv.ParseInt: parsing "0o": invalid syntax"#),
            ),
            (
                "08",
                Err(r#"strconv.ParseInt: parsing "08": invalid syntax"#),
            ),
            (
                "09",
                Err(r#"strconv.ParseInt: parsing "09": invalid syntax"#),
            ),
            ("9223372036854775807", Ok(i64::MAX)),
            (
                "9223372036854775808",
                Err(r#"strconv.ParseInt: parsing "9223372036854775808": value out of range"#),
            ),
            ("-9223372036854775808", Ok(i64::MIN)),
            (
                "-9223372036854775809",
                Err(r#"strconv.ParseInt: parsing "-9223372036854775809": value out of range"#),
            ),
            (
                "99999999999999999999",
                Err(r#"strconv.ParseInt: parsing "99999999999999999999": value out of range"#),
            ),
            (
                "99999999999999999999x",
                Err(r#"strconv.ParseInt: parsing "99999999999999999999x": value out of range"#),
            ),
            (
                "18446744073709551616",
                Err(r#"strconv.ParseInt: parsing "18446744073709551616": value out of range"#),
            ),
            (
                "0xFFFFFFFFFFFFFFFF",
                Err(r#"strconv.ParseInt: parsing "0xFFFFFFFFFFFFFFFF": value out of range"#),
            ),
            (
                "0x1_0000_0000_0000_0000",
                Err(r#"strconv.ParseInt: parsing "0x1_0000_0000_0000_0000": value out of range"#),
            ),
            ("", Err(r#"strconv.ParseInt: parsing "": invalid syntax"#)),
            ("-", Err(r#"strconv.ParseInt: parsing "-": invalid syntax"#)),
            ("+", Err(r#"strconv.ParseInt: parsing "+": invalid syntax"#)),
            (
                "many",
                Err(r#"strconv.ParseInt: parsing "many": invalid syntax"#),
            ),
            (
                " 1",
                Err(r#"strconv.ParseInt: parsing " 1": invalid syntax"#),
            ),
            (
                "1 ",
                Err(r#"strconv.ParseInt: parsing "1 ": invalid syntax"#),
            ),
            (
                "1e3",
                Err(r#"strconv.ParseInt: parsing "1e3": invalid syntax"#),
            ),
            (
                "0x1g",
                Err(r#"strconv.ParseInt: parsing "0x1g": invalid syntax"#),
            ),
            (
                "--1",
                Err(r#"strconv.ParseInt: parsing "--1": invalid syntax"#),
            ),
            (
                "+-1",
                Err(r#"strconv.ParseInt: parsing "+-1": invalid syntax"#),
            ),
            ("١", Err(r#"strconv.ParseInt: parsing "١": invalid syntax"#)),
            (
                "0b2",
                Err(r#"strconv.ParseInt: parsing "0b2": invalid syntax"#),
            ),
            (
                "0o8",
                Err(r#"strconv.ParseInt: parsing "0o8": invalid syntax"#),
            ),
            (
                "0_x1",
                Err(r#"strconv.ParseInt: parsing "0_x1": invalid syntax"#),
            ),
            (
                "0x__1",
                Err(r#"strconv.ParseInt: parsing "0x__1": invalid syntax"#),
            ),
            ("-0x10", Ok(-16)),
            ("-0", Ok(0)),
            ("00", Ok(0)),
            ("0_0", Ok(0)),
            ("1_0_0", Ok(100)),
            (
                "-_1",
                Err(r#"strconv.ParseInt: parsing "-_1": invalid syntax"#),
            ),
            (
                "0x_",
                Err(r#"strconv.ParseInt: parsing "0x_": invalid syntax"#),
            ),
            ("0b_1_0", Ok(2)),
            ("z", Err(r#"strconv.ParseInt: parsing "z": invalid syntax"#)),
            (
                "a\"\n",
                Err(r#"strconv.ParseInt: parsing "a\"\n": invalid syntax"#),
            ),
        ];
        for &(s, want) in table {
            assert_eq!(parse_int(s), want.map_err(str::to_owned), "{s:?}");
        }
    }

    /// Each want is what Go's strconv.ParseBool returns.
    #[test]
    fn parse_bools() {
        let table: &[(&str, Result<bool, &str>)] = &[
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
                "tRUE",
                Err(r#"strconv.ParseBool: parsing "tRUE": invalid syntax"#),
            ),
            (
                "a\"\n",
                Err(r#"strconv.ParseBool: parsing "a\"\n": invalid syntax"#),
            ),
            (
                "maybe",
                Err(r#"strconv.ParseBool: parsing "maybe": invalid syntax"#),
            ),
        ];
        for &(s, want) in table {
            assert_eq!(parse_bool(s), want.map_err(str::to_owned), "{s:?}");
        }
    }

    /// Each want is Go's fmt.Sprintf("%q", r).
    #[test]
    fn quote_runes() {
        for (c, want) in [
            ('x', "'x'"),
            ('\'', r"'\''"),
            ('"', "'\"'"),
            ('\\', r"'\\'"),
            ('\n', r"'\n'"),
            ('\u{7f}', r"'\x7f'"),
            ('\u{c3}', "'Ã'"),
            ('\u{c2}', "'Â'"),
        ] {
            assert_eq!(quote_rune(c), want, "{c:?}");
        }
    }

    /// Each want is cobra's ld(s, t, true).
    #[test]
    fn distances() {
        for (s, t, want) in [
            ("", "", 0),
            ("report", "report", 0),
            ("repor", "report", 1),
            ("repot", "report", 1),
            ("vie", "view", 1),
            ("nope", "report", 5),
            ("", "view", 4),
            ("strip", "", 5),
            ("tsrip", "strip", 2),
            ("VIEW", "view", 0),
            ("é", "e", 2),
            ("İ", "i", 0),
        ] {
            assert_eq!(distance(&go_lower(s), &go_lower(t)), want, "{s:?} {t:?}");
        }
    }
}
