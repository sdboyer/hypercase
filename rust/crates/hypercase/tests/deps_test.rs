// Ported from github.com/sdboyer/hypercase/archive/archive_test.go,
// snapshot/deps_test.go and strip/deps_test.go (368a072): their tests of
// what the packages import.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What hypercase depends on, and what its modules use.
//!
//! Go's hypercase runs `go list -deps` to check that the packages a
//! project's own code and commands import, archive, decl, root, snapshot
//! and strip, and the hypercase command, never import testing, and that the
//! runner never imports strip. hypercase is one crate here, which always
//! links its test harness, so the same facts are checked in the source: the
//! modules a module's code names, and the crates it names, read with
//! proc-macro2's tokenizer. Code under a cfg that names `test`, such as
//! `#[cfg(test)]` or the test support's `#[cfg(any(test, feature =
//! "testkit"))]`, and the files of tests, `*_test.rs`, are left out, as `go
//! list -deps` leaves out test files.
//!
//! The crates hypercase depends on are pinned too, as their manifests and
//! the lock file record them: hypercase may depend on jenny; on regex and
//! regex-syntax, for the regular expressions of issue link patterns; on
//! serde and serde_json, for a registry's JSON and the records a run
//! writes; and on libtest-mimic for its harness. The hypercase command adds
//! only signal-hook, for SIGPIPE. A change to either set is a change to
//! this test.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

/// The crates hypercase depends on, directly or through other crates, its
/// dev-dependencies aside.
const CLOSURE: &[&str] = &[
    // Path dependencies: jenny.
    "jenny",
    // For the regular expressions of issue link patterns: regex, which
    // matches them, and regex-syntax, whose parser reads them, and what
    // regex pulls in.
    "aho-corasick",
    "memchr",
    "regex",
    "regex-automata",
    "regex-syntax",
    // For a registry's JSON and the records a run writes: serde, which
    // derives what each type's JSON holds, and serde_json, which reads and
    // writes it, and what it pulls in beside serde and memchr.
    "itoa",
    "serde",
    "serde_core",
    "serde_derive",
    "serde_json",
    "zmij",
    // The harness, libtest-mimic, and its command line.
    "anstream",
    "anstyle",
    "anstyle-parse",
    "anstyle-query",
    "anstyle-wincon",
    "clap",
    "clap_builder",
    "clap_derive",
    "clap_lex",
    "colorchoice",
    "escape8259",
    "heck",
    "is_terminal_polyfill",
    "libtest-mimic",
    "once_cell_polyfill",
    "proc-macro2",
    "quote",
    "strsim",
    "syn",
    "unicode-ident",
    "utf8parse",
    "windows-link",
    "windows-sys",
];

#[test]
fn dependency_closure() {
    let crates = rust_dir().join("crates");
    let got = closure(&crates.join("hypercase"));
    let want: BTreeSet<String> = CLOSURE.iter().map(|s| s.to_string()).collect();
    assert_eq!(
        got,
        want,
        "hypercase's dependencies changed:\nadded:   {:?}\nremoved: {:?}",
        got.difference(&want).collect::<Vec<_>>(),
        want.difference(&got).collect::<Vec<_>>()
    );
    let mut want_cli = want.clone();
    want_cli.insert("hypercase".to_string());
    want_cli.extend(CLI_EXTRA.iter().map(|s| s.to_string()));
    let got_cli = closure(&crates.join("hypercase-cli"));
    assert_eq!(
        got_cli,
        want_cli,
        "the hypercase command's dependencies changed:\nadded:   {:?}\nremoved: {:?}",
        got_cli.difference(&want_cli).collect::<Vec<_>>(),
        want_cli.difference(&got_cli).collect::<Vec<_>>()
    );
}

/// What the hypercase command depends on beyond hypercase and hypercase's
/// own dependencies: signal-hook, which gives SIGPIPE its default action
/// back when a write meets a closed pipe, so that the command dies of it as
/// Go's does, and what signal-hook pulls in.
const CLI_EXTRA: &[&str] = &["errno", "libc", "signal-hook", "signal-hook-registry"];

/// The modules of the hypercase crate that a project's own code and
/// commands use, which nothing harness-related may reach. Go:
/// TestNoTesting, of archive (for archive and decl), snapshot (for
/// snapshot and root) and strip (for strip).
const NO_HARNESS: &[&str] = &["archive", "decl", "root", "snapshot", "internal::strip"];

/// What the test harness is: the root package's modules, the runner and
/// its registrations, the test kits of internal/gittest and
/// internal/registrytest, and the harness crate.
const HARNESS: &[&str] = &[ROOT, "internal::gittest", "internal::registrytest"];
const HARNESS_CRATE: &str = "libtest_mimic";

/// The name of hypercase's root package among its modules.
const ROOT: &str = "hypercase";

/// The name the hypercase command's code has as a package of its own.
const CLI: &str = "cli";

#[test]
fn test_no_testing() {
    let src = Source::read(&rust_dir().join("crates/hypercase/src"));
    for &pkg in NO_HARNESS {
        if let Some(why) = src.harness_use(pkg) {
            panic!("{pkg} uses the test harness, {why}");
        }
    }
    // snapshot and strip use archive: a scan that sees no use of it sees
    // nothing.
    for pkg in ["snapshot", "internal::strip"] {
        assert!(
            src.reach(pkg).contains_key("archive"),
            "{pkg} reaches no archive module, so the scan can't show what it uses"
        );
    }
}

/// The hypercase command uses nothing harness-related either. Go: strip's
/// TestNoTesting, for cmd/hypercase.
#[test]
fn test_no_testing_command() {
    let src = Source::read(&rust_dir().join("crates/hypercase/src"));
    let cli = Source::read_crate(&rust_dir().join("crates/hypercase-cli/src"), "hypercase");
    if let Some(at) = cli.crates.get(CLI).and_then(|c| c.get(HARNESS_CRATE)) {
        panic!("the hypercase command uses the test harness, {HARNESS_CRATE}, at {at}");
    }
    let used = &cli.uses[CLI];
    assert!(
        used.contains_key("internal::strip"),
        "the hypercase command uses no strip module, so the scan can't show what it uses: {used:?}"
    );
    for (pkg, at) in used {
        if let Some(why) = src.harness_use(pkg) {
            panic!("the hypercase command uses {pkg}, at {at}, which uses the test harness, {why}");
        }
    }
}

/// The runner uses neither strip nor the hypercase command, so no update,
/// and no project's test, runs strip. Go: strip's TestNoUpdateStrips.
#[test]
fn test_no_update_strips() {
    let src = Source::read(&rust_dir().join("crates/hypercase/src"));
    let reached = src.reach(ROOT);
    assert!(
        reached.contains_key("archive"),
        "the runner reaches no archive module, so the scan can't show what it uses: {reached:?}"
    );
    if let Some(via) = reached.get("internal::strip") {
        panic!("the runner uses strip: {via}");
    }
    let deps: BTreeSet<String> = direct_deps(&rust_dir().join("crates/hypercase"))
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert!(
        !deps.contains("hypercase-cli"),
        "the runner depends on the hypercase command"
    );
}

/// A crate's source, as the modules of its packages use one another: Go's
/// packages are directories, and each of hypercase's is a module, archive,
/// decl, internal::registry, or the root package's files at the crate
/// root.
#[derive(Debug, Default)]
struct Source {
    /// For each package, the packages its code names, each with the first
    /// place that names it.
    uses: BTreeMap<String, BTreeMap<String, String>>,
    /// For each package, the crates its code names, each with the first
    /// place that names it.
    crates: BTreeMap<String, BTreeMap<String, String>>,
}

/// The modules at hypercase's crate root that are packages of their own,
/// though no directory: toolchain.rs, which ports no Go file.
const ROOT_FILE_PACKAGES: &[&str] = &["toolchain"];

impl Source {
    /// Reads the hypercase crate's source under `src`.
    fn read(src: &Path) -> Source {
        let mut s = Source::default();
        let mut files = Vec::new();
        rs_files(src, &mut files);
        for file in files {
            let rel: Vec<String> = file
                .strip_prefix(src)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_str().unwrap().to_string())
                .collect();
            let mut module: Vec<String> = rel.clone();
            let last = module.pop().unwrap();
            let stem = last.strip_suffix(".rs").unwrap().to_string();
            if stem != "mod" && stem != "lib" {
                module.push(stem);
            }
            let pkg = package_of(&module);
            s.scan(&file, &pkg, &module, Base::Crate);
        }
        s
    }

    /// Reads the source under `src` of a crate that uses the crate `name`,
    /// as the package of its own name.
    fn read_crate(src: &Path, name: &str) -> Source {
        let mut s = Source::default();
        let mut files = Vec::new();
        rs_files(src, &mut files);
        for file in files {
            s.scan(&file, CLI, &[], Base::Extern(name.to_string()));
        }
        s
    }

    fn scan(&mut self, file: &Path, pkg: &str, module: &[String], base: Base) {
        let text = fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let stream = TokenStream::from_str(&text)
            .unwrap_or_else(|e| panic!("{}: doesn't tokenize: {e}", file.display()));
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        if inner_cfg_test(&tokens) {
            return;
        }
        let mut found = Vec::new();
        walk(&tokens, module, &base, &mut found);
        self.uses.entry(pkg.to_string()).or_default();
        for f in found {
            let at = format!("{}:{}", file.display(), f.line);
            match f.what {
                Found::Path(p) => {
                    let dep = package_of(&p);
                    if dep != pkg {
                        self.uses
                            .entry(pkg.to_string())
                            .or_default()
                            .entry(dep)
                            .or_insert(at);
                    }
                }
                Found::Crate(c) => {
                    self.crates
                        .entry(pkg.to_string())
                        .or_default()
                        .entry(c)
                        .or_insert(at);
                }
            }
        }
    }

    /// The packages `pkg` reaches through the packages it names, each with
    /// a chain of uses that reaches it.
    fn reach(&self, pkg: &str) -> BTreeMap<String, String> {
        let mut reached: BTreeMap<String, String> = BTreeMap::new();
        let mut todo = vec![(pkg.to_string(), String::new())];
        reached.insert(pkg.to_string(), pkg.to_string());
        while let Some((p, via)) = todo.pop() {
            let Some(used) = self.uses.get(&p) else {
                continue;
            };
            for (dep, at) in used {
                if reached.contains_key(dep) {
                    continue;
                }
                let chain = if via.is_empty() {
                    format!("{p} names {dep} at {at}")
                } else {
                    format!("{via}; {p} names {dep} at {at}")
                };
                reached.insert(dep.clone(), chain.clone());
                todo.push((dep.clone(), chain));
            }
        }
        reached.remove(pkg);
        reached
    }

    /// The first part of the test harness that `pkg` uses, directly or
    /// through the packages it names, with how it reaches it.
    fn harness_use(&self, pkg: &str) -> Option<String> {
        let mut reached = self.reach(pkg);
        reached.insert(pkg.to_string(), String::new());
        for (p, via) in &reached {
            if HARNESS.contains(&p.as_str()) {
                return Some(match &via[..] {
                    "" => p.clone(),
                    via => format!("{p}: {via}"),
                });
            }
            if let Some(at) = self.crates.get(p).and_then(|c| c.get(HARNESS_CRATE)) {
                return Some(match &via[..] {
                    "" => format!("{HARNESS_CRATE}: {p} names it at {at}"),
                    via => format!("{HARNESS_CRATE}: {via}; {p} names it at {at}"),
                });
            }
        }
        None
    }
}

/// The package of the module at crate-relative `path`.
fn package_of(path: &[String]) -> String {
    match path.first().map(String::as_str) {
        Some("internal") => match path.get(1) {
            Some(p) => format!("internal::{p}"),
            None => "internal".to_string(),
        },
        Some(p @ ("archive" | "decl" | "root" | "snapshot" | "strip")) => p.to_string(),
        Some(p) if ROOT_FILE_PACKAGES.contains(&p) => p.to_string(),
        _ => ROOT.to_string(),
    }
}

/// The `.rs` files under `dir` that aren't tests' files.
fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap().to_str().unwrap();
        if p.is_dir() {
            rs_files(&p, out);
        } else if name.ends_with(".rs") && !name.ends_with("_test.rs") {
            out.push(p);
        }
    }
}

/// Where a crate-relative path starts in the code scanned: at `crate` in
/// the crate itself, or at the crate's name in a crate that uses it.
enum Base {
    Crate,
    Extern(String),
}

/// What the scan found, and on which line.
struct Hit {
    what: Found,
    line: usize,
}

enum Found {
    /// A path into the crate scanned, from its root.
    Path(Vec<String>),
    /// A crate, by name.
    Crate(String),
}

/// Whether a file has an inner attribute that [`is_cfg_test`] tells is a
/// cfg of tests, such as `#![cfg(test)]`.
fn inner_cfg_test(tokens: &[TokenTree]) -> bool {
    tokens.windows(3).any(|w| {
        matches!((&w[0], &w[1]), (TokenTree::Punct(a), TokenTree::Punct(b)) if a.as_char() == '#' && b.as_char() == '!')
            && matches!(&w[2], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && is_cfg_test(g.stream()))
    })
}

/// Whether an attribute's tokens are a cfg of tests or the test support:
/// `cfg(test)`, or a cfg that names test and not `not`, as the testkit
/// feature's `cfg(any(test, feature = "testkit"))` does.
fn is_cfg_test(attr: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = attr.into_iter().collect();
    let [TokenTree::Ident(cfg), TokenTree::Group(args)] = &tokens[..] else {
        return false;
    };
    if cfg != "cfg" {
        return false;
    }
    let mut idents = Vec::new();
    idents_of(args.stream(), &mut idents);
    idents.iter().any(|i| i == "test") && !idents.iter().any(|i| i == "not")
}

fn idents_of(stream: TokenStream, out: &mut Vec<String>) {
    for t in stream {
        match t {
            TokenTree::Ident(i) => out.push(i.to_string()),
            TokenTree::Group(g) => idents_of(g.stream(), out),
            _ => {}
        }
    }
}

/// Whether `tokens[i..]` starts with `::`.
fn path_sep(tokens: &[TokenTree], i: usize) -> bool {
    matches!(
        (tokens.get(i), tokens.get(i + 1)),
        (Some(TokenTree::Punct(a)), Some(TokenTree::Punct(b)))
            if a.as_char() == ':' && a.spacing() == Spacing::Joint && b.as_char() == ':'
    )
}

/// Collects the paths and crates `tokens` name, in the module at `module`.
fn walk(tokens: &[TokenTree], module: &[String], base: &Base, out: &mut Vec<Hit>) {
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        // An item under a cfg of tests, as is_cfg_test tells one, is left
        // out: skip to the end of the item, its `;` or its body.
        if let (TokenTree::Punct(p), Some(TokenTree::Group(g))) = (t, tokens.get(i + 1))
            && p.as_char() == '#'
            && g.delimiter() == Delimiter::Bracket
            && is_cfg_test(g.stream())
        {
            i += 2;
            while i < tokens.len() {
                match &tokens[i] {
                    TokenTree::Punct(p) if p.as_char() == ';' => break,
                    TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => break,
                    _ => i += 1,
                }
            }
            i += 1;
            continue;
        }
        match t {
            // An inline module: its paths are relative to it.
            TokenTree::Ident(m) if m == "mod" => {
                if let (Some(TokenTree::Ident(name)), Some(TokenTree::Group(g))) =
                    (tokens.get(i + 1), tokens.get(i + 2))
                    && g.delimiter() == Delimiter::Brace
                {
                    let mut inner = module.to_vec();
                    inner.push(name.to_string());
                    let body: Vec<TokenTree> = g.stream().into_iter().collect();
                    walk(&body, &inner, base, out);
                    i += 3;
                    continue;
                }
            }
            TokenTree::Ident(id) => {
                let name = id.to_string();
                let line = id.span().start().line;
                let after_sep = i >= 2 && path_sep(tokens, i - 2);
                let start: Option<Vec<String>> = match (&name[..], base) {
                    _ if after_sep => None,
                    ("crate", Base::Crate) => Some(Vec::new()),
                    ("self", Base::Crate) => Some(module.to_vec()),
                    ("super", Base::Crate) => {
                        let mut m = module.to_vec();
                        m.pop();
                        Some(m)
                    }
                    (n, Base::Extern(c)) if n == c => Some(Vec::new()),
                    _ => None,
                };
                if let Some(start) = start
                    && path_sep(tokens, i + 1)
                {
                    let (paths, next) = path(tokens, i + 3, start);
                    for p in paths {
                        out.push(Hit {
                            what: Found::Path(p),
                            line,
                        });
                    }
                    i = next;
                    continue;
                }
                if !after_sep && name == HARNESS_CRATE {
                    out.push(Hit {
                        what: Found::Crate(name),
                        line,
                    });
                }
            }
            TokenTree::Group(g) => {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                walk(&inner, module, base, out);
            }
            _ => {}
        }
        i += 1;
    }
}

/// The paths that start at `tokens[i]`, after a `::`, below `prefix`, and
/// the index past them. A `{...}` group gives one path for each of its
/// elements; `self` in one names the prefix itself.
fn path(tokens: &[TokenTree], mut i: usize, mut prefix: Vec<String>) -> (Vec<Vec<String>>, usize) {
    loop {
        match tokens.get(i) {
            Some(TokenTree::Ident(id)) if id == "super" => {
                prefix.pop();
            }
            Some(TokenTree::Ident(id)) => prefix.push(id.to_string()),
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                let inner: Vec<TokenTree> = g.stream().into_iter().collect();
                let mut paths = Vec::new();
                for elem in inner.split(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ','))
                {
                    match elem.first() {
                        None => {}
                        Some(TokenTree::Ident(id)) if id == "self" => paths.push(prefix.clone()),
                        Some(_) => paths.extend(path(elem, 0, prefix.clone()).0),
                    }
                }
                return (paths, i + 1);
            }
            // `*`, or the end of the path.
            _ => return (vec![prefix], i),
        }
        if path_sep(tokens, i + 1) {
            i += 3;
        } else {
            return (vec![prefix], i + 1);
        }
    }
}

/// The Rust tree, `rust/`, whose `crates/` has hypercase's crates.
fn rust_dir() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize()
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
}

/// The names of the crates the crate at `dir` depends on, directly or
/// through other crates, as the manifests declare them for a path
/// dependency, and as the workspace's lock file records them for a
/// dependency from a registry.
fn closure(dir: &Path) -> BTreeSet<String> {
    let lock = Lock::read(&workspace_root_of(Path::new(env!("CARGO_MANIFEST_DIR"))));
    let mut seen = BTreeSet::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for dep in direct_deps(&dir) {
            if !seen.insert(dep.name.clone()) {
                continue;
            }
            match dep.path {
                Some(path) => todo.push(path),
                None => lock.closure(&dep.name, &mut seen),
            }
        }
    }
    seen
}

/// What these tests read of Cargo.lock: each registry package's
/// dependencies, by its name and version. Several versions of a package
/// can be locked, each with dependencies of its own.
struct Lock {
    /// Each version's dependencies, as the lock file names them: `name`
    /// where one version of the package is locked, and `name version`
    /// where more are.
    deps: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

impl Lock {
    fn read(root: &Path) -> Lock {
        let file = root.join("Cargo.lock");
        let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let mut deps: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
        for pkg in text.split("[[package]]").skip(1) {
            let mut name = None;
            let mut version = None;
            let mut registry = false;
            let mut list = BTreeSet::new();
            let mut in_deps = false;
            for line in pkg.lines() {
                let line = line.trim();
                if in_deps {
                    if line == "]" {
                        in_deps = false;
                    } else {
                        list.insert(line.trim_end_matches(',').trim_matches('"').to_string());
                    }
                } else if let Some(v) = line.strip_prefix("name = ") {
                    name = Some(v.trim_matches('"').to_string());
                } else if let Some(v) = line.strip_prefix("version = ") {
                    version = Some(v.trim_matches('"').to_string());
                } else if line.starts_with("source = \"registry+") {
                    registry = true;
                } else if line == "dependencies = [" {
                    in_deps = true;
                }
            }
            let name = name.unwrap_or_else(|| panic!("{}: a package with no name", file.display()));
            if registry {
                let version =
                    version.unwrap_or_else(|| panic!("{}: {name} has no version", file.display()));
                deps.entry(name).or_default().insert(version, list);
            }
        }
        Lock { deps }
    }

    /// Adds the dependencies of every locked version of the registry
    /// package `name`, a manifest's dependency, which names no version,
    /// and theirs, to `seen`.
    fn closure(&self, name: &str, seen: &mut BTreeSet<String>) {
        let versions = self
            .deps
            .get(name)
            .unwrap_or_else(|| panic!("Cargo.lock locks no registry package {name}"));
        let mut walked = BTreeSet::new();
        for version in versions.keys() {
            self.walk(name, version, seen, &mut walked);
        }
    }

    /// Adds the dependencies of `version` of the registry package `name`,
    /// and theirs, to `seen`, walking each version once.
    fn walk(
        &self,
        name: &str,
        version: &str,
        seen: &mut BTreeSet<String>,
        walked: &mut BTreeSet<(String, String)>,
    ) {
        if !walked.insert((name.to_string(), version.to_string())) {
            return;
        }
        for dep in &self.deps[name][version] {
            let mut words = dep.split(' ');
            let dep_name = words.next().unwrap();
            let versions = self
                .deps
                .get(dep_name)
                .unwrap_or_else(|| panic!("Cargo.lock locks no registry package {dep_name}"));
            let dep_version = match words.next() {
                Some(v) => v,
                None => {
                    assert!(
                        versions.len() == 1,
                        "{name} {version} depends on {dep_name}, of which several versions are locked"
                    );
                    versions.keys().next().unwrap()
                }
            };
            seen.insert(dep_name.to_string());
            self.walk(dep_name, dep_version, seen, walked);
        }
    }
}

/// A dependency as a manifest declares it.
#[derive(Debug, Default)]
struct Dep {
    /// The name of the package depended on: the `package` key, or else the
    /// dependency's key.
    name: String,
    /// The directory of a path dependency.
    path: Option<PathBuf>,
}

/// The packages the manifest in `dir` depends on in its `dependencies` and
/// `build-dependencies` tables and their target-specific forms. A
/// dependency inherited from the workspace (`workspace = true`) is resolved
/// in the root manifest of the workspace the package is in.
fn direct_deps(dir: &Path) -> Vec<Dep> {
    let manifest = Manifest::read(dir);
    let mut deps = Vec::new();
    for (key, attrs) in &manifest.deps {
        let (attrs, base) = if attrs.get("workspace").map(String::as_str) == Some("true") {
            let root = workspace_root_of(dir);
            let ws = Manifest::read(&root);
            let attrs = ws
                .workspace_deps
                .get(key)
                .unwrap_or_else(|| panic!("{}: no workspace dependency {key}", root.display()))
                .clone();
            (attrs, root)
        } else {
            (attrs.clone(), dir.to_path_buf())
        };
        let path = attrs.get("path").map(|p| base.join(p));
        let name = match (&path, attrs.get("package")) {
            (_, Some(package)) => package.clone(),
            (Some(path), None) => Manifest::read(path).name,
            (None, None) => key.clone(),
        };
        deps.push(Dep { name, path });
    }
    deps
}

/// The nearest directory at or above `dir` with a manifest that has a
/// `[workspace]` table, as cargo finds a package's workspace.
fn workspace_root_of(dir: &Path) -> PathBuf {
    let mut d = dir
        .canonicalize()
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    loop {
        if d.join("Cargo.toml").is_file() && Manifest::read(&d).is_workspace {
            return d;
        }
        assert!(d.pop(), "{}: not in a workspace", dir.display());
    }
}

/// What these tests read of a Cargo.toml: the package's name, its
/// dependencies, and the workspace's dependencies, each with its string and
/// boolean attributes.
#[derive(Debug, Default)]
struct Manifest {
    name: String,
    is_workspace: bool,
    deps: BTreeMap<String, BTreeMap<String, String>>,
    workspace_deps: BTreeMap<String, BTreeMap<String, String>>,
}

/// Where a key in a manifest goes.
enum Section {
    Package,
    /// A table of dependencies, each a key; workspace or not.
    Deps(bool),
    /// The table of one dependency, by name; workspace or not.
    Dep(bool, String),
    Other,
}

impl Manifest {
    /// Reads the manifest in `dir`. It parses the subset of TOML that
    /// manifests use, and fails on a line in a dependency table that it
    /// does not understand, so that it never misses a dependency.
    fn read(dir: &Path) -> Manifest {
        let file = dir.join("Cargo.toml");
        let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let mut m = Manifest::default();
        let mut section = Section::Other;
        let mut lines = text.lines().enumerate();
        while let Some((n, line)) = lines.next() {
            let mut line = strip_comment(line).trim().to_string();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                let header = line.trim_start_matches('[').trim_end_matches(']');
                let keys = split_top(header, '.');
                let keys: Vec<&str> = keys.iter().map(|k| k.trim()).collect();
                if keys == ["workspace"] {
                    m.is_workspace = true;
                }
                section = section_of(&keys);
                continue;
            }
            // A value may continue over lines until its brackets close.
            while depth(&line) > 0 {
                let (_, next) = lines
                    .next()
                    .unwrap_or_else(|| panic!("{}:{}: unclosed value", file.display(), n + 1));
                line.push(' ');
                line.push_str(strip_comment(next).trim());
            }
            let Some((key, value)) = line.split_once('=') else {
                if matches!(section, Section::Deps(_) | Section::Dep(..)) {
                    panic!("{}:{}: not `key = value`: {line}", file.display(), n + 1);
                }
                continue;
            };
            let keys: Vec<String> = split_top(key.trim(), '.')
                .iter()
                .map(|k| unquote(k.trim()))
                .collect();
            let value = value.trim();
            match &section {
                Section::Package => {
                    if keys == ["name"] {
                        m.name = unquote(value);
                    }
                }
                Section::Deps(ws) => {
                    let table = if *ws {
                        &mut m.workspace_deps
                    } else {
                        &mut m.deps
                    };
                    let attrs = table.entry(keys[0].clone()).or_default();
                    match &keys[1..] {
                        // `name = "version"` or `name = { ... }`.
                        [] => {
                            if let Some(inner) = value.strip_prefix('{') {
                                let inner = inner.strip_suffix('}').unwrap_or_else(|| {
                                    panic!("{}:{}: unclosed table", file.display(), n + 1)
                                });
                                for kv in split_top(inner, ',') {
                                    if let Some((k, v)) = kv.split_once('=') {
                                        attrs.insert(unquote(k.trim()), unquote(v.trim()));
                                    }
                                }
                            } else {
                                attrs.insert("version".to_string(), unquote(value));
                            }
                        }
                        // `name.attr = value`.
                        [attr] => {
                            attrs.insert(attr.clone(), unquote(value));
                        }
                        _ => panic!("{}:{}: unexpected key {key}", file.display(), n + 1),
                    }
                }
                Section::Dep(ws, name) => {
                    let table = if *ws {
                        &mut m.workspace_deps
                    } else {
                        &mut m.deps
                    };
                    if let [attr] = &keys[..] {
                        table
                            .entry(name.clone())
                            .or_default()
                            .insert(attr.clone(), unquote(value));
                    }
                }
                Section::Other => {}
            }
        }
        m
    }
}

fn section_of(keys: &[&str]) -> Section {
    let is_deps = |k: &str| k == "dependencies" || k == "build-dependencies";
    match keys {
        ["package"] => Section::Package,
        [k] if is_deps(k) => Section::Deps(false),
        ["target", _, k] if is_deps(k) => Section::Deps(false),
        [k, name] if is_deps(k) => Section::Dep(false, unquote(name)),
        ["target", _, k, name] if is_deps(k) => Section::Dep(false, unquote(name)),
        ["workspace", "dependencies"] => Section::Deps(true),
        ["workspace", "dependencies", name] => Section::Dep(true, unquote(name)),
        _ => Section::Other,
    }
}

/// `line` without a comment, which starts at a `#` outside a string.
fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '#') => return &line[..i],
            _ => {}
        }
    }
    line
}

/// The pieces of `s` between the `sep`s that are outside strings, brackets
/// and braces.
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let (mut out, mut start, mut nest, mut quote) = (Vec::new(), 0, 0, None);
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '[' | '{') => nest += 1,
            (None, ']' | '}') => nest -= 1,
            (None, _) if c == sep && nest == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// How many more brackets and braces `s` opens than it closes, outside
/// strings.
fn depth(s: &str) -> i32 {
    let (mut nest, mut quote) = (0, None);
    for c in s.chars() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '[' | '{') => nest += 1,
            (None, ']' | '}') => nest -= 1,
            _ => {}
        }
    }
    nest
}

/// A key or value without its quotes. Manifests' paths, names and versions
/// need no escapes.
fn unquote(s: &str) -> String {
    for q in ['"', '\''] {
        if let Some(inner) = s.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return inner.to_string();
        }
    }
    s.to_string()
}
