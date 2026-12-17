// Ported from github.com/sdboyer/hypercase/rootcheck.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use jenny::quote::quote;

use crate::archive::{
    self, FLAWS, GAPS, Gap, InputKind, NAME_RULE, OUT, PERTURBATION, PROPERTIES, Statement, VIA,
    split_input, valid_name,
};
use crate::harness::NodeRun;
use crate::internal::{cases, osfs, registry, walk};
use crate::run::{Runner, and_list, problem_lines, problem_list};
use crate::toolchain::{ROOT, TEST_FILE};

impl Runner {
    /// The root-package check: it reads every registry over the corpus root
    /// and every archive in the directories they declare, and reports what
    /// no test owns, and the problems of an archive as a whole. It reads
    /// only files on disk and runs nothing, so its result doesn't depend on
    /// which packages ran, or in what order. Go: rootCheck.
    pub(crate) fn root_check(&self, t: &mut NodeRun<'_>, found: &[registry::Found]) {
        /// A registry, and its package.
        struct PkgReg {
            pkg: String,
            reg: registry::Registry,
            /// The package's directory holds a test file, as
            /// [`registry::has_test_file`] reports it. Any such file counts,
            /// even one with no test that runs what the registry records.
            tested: bool,
        }
        let mut regs = Vec::new();
        let mut other_roots = BTreeSet::new();
        for f in found {
            let rel = self.rel(&f.path);
            let data = match osfs::read_file(&f.path) {
                Ok(data) => data,
                Err(err) => {
                    t.error(format_args!("reading {rel}: {}", err));
                    continue;
                }
            };
            // Another corpus root's registry is left to that root's check,
            // whatever its format.
            if let Ok(h) = registry::peek(&data)
                && h.corpus_root != self.root_rel
            {
                // Go's filepath.FromSlash, the identity on Unix, the one
                // system this port runs on.
                other_roots.insert(jenny::fs::join(&[
                    self.workspace_root.as_str(),
                    h.corpus_root.as_str(),
                ]));
                continue;
            }
            let g = registry::parse(&data);
            let tested = registry::has_test_file(&f.pkg);
            let g = match g {
                Err(err) if tested => {
                    t.error(format_args!(
                        "{rel} can't be read: {}.\nRun {} to write it.",
                        err,
                        self.update_cmd()
                    ));
                    continue;
                }
                Err(err) => {
                    t.error(format_args!(
                        "{rel} can't be read: {}, and {} holds no {}, so no update writes it.\nDelete it.",
                        err,
                        self.rel(&f.pkg),
                        TEST_FILE.rust
                    ));
                    continue;
                }
                Ok(g) => g,
            };
            regs.push(PkgReg {
                pkg: self.pkg_name(&f.pkg),
                reg: g,
                tested,
            });
            if !tested {
                t.error(format_args!(
                    "{rel} is a registry, and {} holds no {}, so no test compares it, and it still claims sections.\nDelete it, or restore the package's tests.",
                    self.rel(&f.pkg),
                    TEST_FILE.rust
                ));
            }
        }

        // Tests, converters, types, flaws and root-package checks, merged
        // across packages. A map whose keys Go sorts before it reads them
        // is a BTreeMap.
        // suite → the packages that own it
        let mut suite_pkgs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // converter → the packages that own it
        let mut converter_pkgs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // converter → the packages with no test file whose registries own
        // it
        let mut untested_converters: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // corpus → the tests over it
        let mut claimed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        // corpus → the file converters whose tests are over it
        let mut products: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        // converter → the packages that only use it
        let mut used_pkgs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // the corpus types' directories, and the suites' Corpus
        let mut declared: BTreeSet<String> = BTreeSet::new();
        // directory → type entry → packages
        let mut type_entries: BTreeMap<String, HashMap<String, Vec<String>>> = BTreeMap::new();
        // directory → type entries, in the order of the packages
        let mut type_order: HashMap<String, Vec<String>> = HashMap::new();
        // flaw → description → packages
        let mut flaw_entries: BTreeMap<String, HashMap<String, Vec<String>>> = BTreeMap::new();
        // flaw → descriptions, in the order of the packages
        let mut flaw_order: HashMap<String, Vec<String>> = HashMap::new();
        // property → description → packages
        let mut prop_entries: BTreeMap<String, HashMap<String, Vec<String>>> = BTreeMap::new();
        // property → descriptions, in the order of the packages
        let mut prop_order: HashMap<String, Vec<String>> = HashMap::new();
        // property → the hypotheses whose predicates classify it, each as
        // "the hypothesis <name> in <package>"
        let mut predicates: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // converter → the entries of the registries with tests that own or
        // use it, in the order of the packages
        let mut converter_entries: BTreeMap<String, Vec<ConverterEntry>> = BTreeMap::new();
        // directory → the perturbations its corpus types list
        let mut perturbations: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        // directory → the perturbations its corpus types list in packages with
        // tests
        let mut need_owner: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        // perturbation → the packages that own it
        let mut tr_pkgs: BTreeMap<TrKey, Vec<String>> = BTreeMap::new();
        // perturbation → the packages with no test file whose registries own it
        let mut untested_trs: BTreeMap<TrKey, Vec<String>> = BTreeMap::new();
        let mut root_pkgs = Vec::new();
        let mut claim = |name: &str, corpora: &[String]| {
            for corpus in corpora {
                claimed
                    .entry(corpus.clone())
                    .or_default()
                    .insert(name.to_owned());
            }
        };
        for g in &regs {
            // A registry in a package with no test file records what no
            // test runs, so its package owns and uses nothing: no test,
            // converter or perturbation. Nor does a perturbation it lists
            // need an owner, nor is its entry of a converter compared with
            // the others', which are compared for what each package's runs
            // do with the converter. Its sections stay claimed, since the
            // registry's own error reports them, and the converters and
            // perturbations it owns are kept apart, so a message that finds
            // no owner names it. What still counts where registries are
            // compared is its root-package check, its corpus types and its
            // flaws, the stricter choice: a second root-package check, or a
            // corpus type or flaw another package declares differently,
            // still fails.
            if g.reg.root_package {
                root_pkgs.push(g.pkg.clone());
            }
            for d in g.reg.declarations() {
                let entry = match d.r#type {
                    Some(ct) => type_entry(ct),
                    None => RAW_ENTRY.to_owned(),
                };
                // Go: declare.
                declared.insert(d.dir.clone());
                let entries = type_entries.entry(d.dir.clone()).or_default();
                if !entries.contains_key(&entry) {
                    type_order
                        .entry(d.dir.clone())
                        .or_default()
                        .push(entry.clone());
                }
                let pkgs = entries.entry(entry).or_default();
                if pkgs.last() != Some(&g.pkg) {
                    pkgs.push(g.pkg.clone());
                }
            }
            for s in &g.reg.suites {
                claim(&s.name, &s.corpora);
                if g.tested {
                    suite_pkgs
                        .entry(s.name.clone())
                        .or_default()
                        .push(g.pkg.clone());
                }
            }
            for l in &g.reg.converters {
                if g.tested {
                    converter_entries
                        .entry(l.name.clone())
                        .or_default()
                        .push(ConverterEntry {
                            pkg: g.pkg.clone(),
                            converter: l.clone(),
                        });
                }
                if !l.owned {
                    if g.tested {
                        used_pkgs
                            .entry(l.name.clone())
                            .or_default()
                            .push(g.pkg.clone());
                    }
                    continue;
                }
                claim(&l.name, &l.corpora);
                if l.file {
                    for corpus in &l.corpora {
                        products
                            .entry(corpus.clone())
                            .or_default()
                            .insert(l.name.clone());
                    }
                }
                let owners = if g.tested {
                    &mut converter_pkgs
                } else {
                    &mut untested_converters
                };
                owners
                    .entry(l.name.clone())
                    .or_default()
                    .push(g.pkg.clone());
            }
            for ct in &g.reg.types {
                let listed = perturbations.entry(ct.dir.clone()).or_default();
                for tr in &ct.perturbations {
                    listed.insert(tr.name.clone());
                    if g.tested {
                        need_owner
                            .entry(ct.dir.clone())
                            .or_default()
                            .insert(tr.name.clone());
                    }
                    if !tr.owned {
                        continue;
                    }
                    let k = TrKey {
                        dir: ct.dir.clone(),
                        name: tr.name.clone(),
                    };
                    let owners = if g.tested {
                        &mut tr_pkgs
                    } else {
                        &mut untested_trs
                    };
                    owners.entry(k).or_default().push(g.pkg.clone());
                }
            }
            for p in &g.reg.flaws {
                let entries = flaw_entries.entry(p.name.clone()).or_default();
                if !entries.contains_key(&p.description) {
                    flaw_order
                        .entry(p.name.clone())
                        .or_default()
                        .push(p.description.clone());
                }
                entries
                    .entry(p.description.clone())
                    .or_default()
                    .push(g.pkg.clone());
            }
            for p in &g.reg.properties {
                let entries = prop_entries.entry(p.name.clone()).or_default();
                if !entries.contains_key(&p.description) {
                    prop_order
                        .entry(p.name.clone())
                        .or_default()
                        .push(p.description.clone());
                }
                entries
                    .entry(p.description.clone())
                    .or_default()
                    .push(g.pkg.clone());
            }
            for c in g.reg.checks.iter().flatten() {
                if let Some(h) = &c.hypothesis
                    && h.predicate.is_some()
                {
                    predicates
                        .entry(h.property.clone())
                        .or_default()
                        .push(format!("the hypothesis {} in {}", c.name, g.pkg));
                }
            }
        }
        if root_pkgs.len() > 1 {
            t.error(format_args!(
                "{} register the root-package check for {}. It runs once per corpus root.\nRegister it in one package.",
                and_list(&root_pkgs),
                self.root_name()
            ));
        }
        // Converters and suites draw their names from one set, the test
        // names, so the duplicate-test check runs over both. A converter
        // that no package owns draws from it too, since owning it would
        // make it a test.
        let tests: BTreeSet<&String> = suite_pkgs.keys().chain(converter_pkgs.keys()).collect();
        let none = Vec::new();
        for name in tests {
            let (holders, why, fix) = duplicate_test(
                suite_pkgs.get(name).unwrap_or(&none),
                converter_pkgs.get(name).unwrap_or(&none),
                used_pkgs.get(name).unwrap_or(&none),
            );
            if !holders.is_empty() {
                t.error(format_args!("the test {name} is {holders}. {why}\n{fix}"));
            }
        }
        for (name, users) in &used_pkgs {
            if converter_pkgs
                .get(name)
                .is_some_and(|pkgs| !pkgs.is_empty())
            {
                continue;
            }
            let mut untested = String::new();
            let mut fix =
                "Own the converter in one of them: give it to hypercase.Own in place of hypercase.Use."
                    .to_owned();
            if let Some(pkgs) = untested_converters
                .get(name)
                .filter(|pkgs| !pkgs.is_empty())
            {
                let (why, restore) = untested_owners("converter", pkgs);
                untested = format!(" {why}");
                fix = format!(
                    "{restore} own the converter in one of the packages that use it: give it to hypercase.Own in place of hypercase.Use."
                );
            }
            // Owning the converter while a suite holds its name would make
            // the test owned twice, so the fix waits on the collision's,
            // which the duplicate-test check reports.
            if suite_pkgs.get(name).is_some_and(|pkgs| !pkgs.is_empty()) {
                fix = format!(
                    "Once no suite shares the converter's name, {}",
                    lower_first(&fix)
                );
            }
            t.error(format_args!(
                "the converter {name} is used by {}, and no package owns it, so its error is recorded nowhere.{untested}\n{fix}",
                and_list(users)
            ));
        }
        // Registries that differ where the packages' code agrees are stale,
        // such as one edited by hand, so each comparison's fix says how the
        // update ends that.
        let stale = format!(
            "If they register one declaration already, a registry is stale: run {}, which rewrites the registry of every package with tests.",
            self.update_cmd()
        );
        for (dir, entries) in &type_entries {
            if entries.len() < 2 {
                continue;
            }
            let mut lines = Vec::new();
            let mut raw = false;
            for e in &type_order[dir] {
                lines.push(format!("  {}: {e}", and_list(&entries[e])));
                raw = raw || e == RAW_ENTRY;
            }
            let mut fix = format!(
                "Declare the type once, in a package the others import, and register that declaration. {stale}"
            );
            if raw {
                fix = format!(
                    "A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run {}, which rewrites the registry of every package with tests.",
                    self.update_cmd()
                );
            }
            t.error(format_args!(
                "the corpus directory {dir} has two different corpus types:\n{}\nAn archive's directory gives its type. {fix}",
                lines.join("\n")
            ));
        }
        for (dir, names) in &need_owner {
            for name in names {
                let k = TrKey {
                    dir: dir.clone(),
                    name: name.clone(),
                };
                let pkgs = tr_pkgs.get(&k).unwrap_or(&none);
                if pkgs.is_empty() {
                    let mut untested = String::new();
                    let mut fix =
                        "Give it to hypercase.Own in one package that registers its corpus type."
                            .to_owned();
                    if let Some(u) = untested_trs.get(&k).filter(|u| !u.is_empty()) {
                        let (why, restore) = untested_owners("perturbation", u);
                        untested = format!(" {why}");
                        fix = format!(
                            "{restore} give the perturbation to hypercase.Own in another package that registers its corpus type."
                        );
                    }
                    t.error(format_args!(
                        "the perturbation {name}, of testdata/{dir}/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.{untested}\n{fix}"
                    ));
                } else if pkgs.len() > 1 {
                    t.error(format_args!(
                        "the perturbation {name}, of testdata/{dir}/, is owned by {}. One package owns each perturbation.\nOwn it in one of them.",
                        and_list(pkgs)
                    ));
                }
            }
        }
        for (name, entries) in &flaw_entries {
            if entries.len() < 2 {
                continue;
            }
            let lines: Vec<String> = flaw_order[name]
                .iter()
                .map(|d| format!("  {}: {}", and_list(&entries[d]), quote(d)))
                .collect();
            t.error(format_args!(
                "the flaw {name} has two different entries:\n{}\nDeclare the flaw once, in a package the others import, and register that declaration. {stale}",
                lines.join("\n")
            ));
        }
        for (name, entries) in &prop_entries {
            if entries.len() < 2 {
                continue;
            }
            let lines: Vec<String> = prop_order[name]
                .iter()
                .map(|d| format!("  {}: {}", and_list(&entries[d]), quote(d)))
                .collect();
            t.error(format_args!(
                "the property {name} has two different entries:\n{}\nDeclare the property once, in a package the others import, and register that declaration. {stale}",
                lines.join("\n")
            ));
        }
        for (name, hs) in &predicates {
            if hs.len() > 1 {
                t.error(format_args!(
                    "{} each classify inputs by a predicate for the property {name}. A corpus root has one predicate per property, so an input's polarity is one fact.\nGive the predicate to one hypothesis, and let the others classify by statements.",
                    and_list(hs)
                ));
            }
        }
        for (name, entries) in &converter_entries {
            let mut differ = Vec::new();
            let mut blocks = Vec::new();
            let file_converter = entries.iter().any(|e| e.converter.file);
            for f in CONVERTER_FIELDS {
                // value → packages
                let mut pkgs: HashMap<String, Vec<String>> = HashMap::new();
                let mut order = Vec::new();
                for e in entries {
                    let v = (f.value)(&e.converter);
                    if !pkgs.contains_key(&v) {
                        order.push(v.clone());
                    }
                    pkgs.entry(v).or_default().push(e.pkg.clone());
                }
                if order.len() < 2 {
                    continue;
                }
                differ.push(f.name.to_owned());
                blocks.push(format!("  {}:", f.name));
                for v in &order {
                    blocks.push(format!("    {}: {v}", and_list(&pkgs[v])));
                }
            }
            if differ.is_empty() {
                continue;
            }
            let why = if file_converter {
                "a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it"
            } else {
                "a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does"
            };
            t.error(format_args!(
                "the registries that own or use the converter {name} differ in {}:\n{}\nEvery package that owns or uses a converter registers one declaration of it: {why}. Declare the converter once, in a package the others import, and register that declaration. {stale}",
                and_list(&differ),
                blocks.join("\n")
            ));
        }
        self.used_paths(t, &converter_entries, &converter_pkgs);

        // The archives, and the directories that hold them, as hypercase
        // strip walks them. A corpus root with no testdata/ holds none.
        let td = jenny::fs::join(&[self.corpus_root.as_str(), "testdata"]);
        // corpus → archive file names
        let mut archives: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // directories, relative to td
        let mut undeclared: BTreeSet<String> = BTreeSet::new();
        if !osfs::lstat(&td).is_err_and(|err| err.is_not_exist()) {
            let (links, err) = walk::testdata(&td, &other_roots, &mut |p, d| {
                // Go's filepath.ToSlash, the identity on Unix.
                let dir = must_rel(&td, &jenny::fs::dir(p));
                let is_corpus = declared.contains(&dir);
                if archive::is_temp(d.name()) && is_corpus {
                    t.error(format_args!(
                        "{} is a temp file left by a write that was cut short.\nDelete it.",
                        self.rel(p)
                    ));
                } else if d.name().ends_with(".txtar") && is_corpus {
                    archives.entry(dir).or_default().push(d.name().to_owned());
                } else if d.name().ends_with(".txtar") {
                    undeclared.insert(dir);
                }
            });
            if let Some(err) = err {
                t.error(format_args!("reading {}: {}", self.rel(&td), err));
            }
            if !links.is_empty() {
                let (reason, it) = walk::link_reason(&td, &links, &|p| self.rel(p));
                t.error(format_args!(
                    "{reason}.\n{}.",
                    walk::LINK_FIX.replacen("%s", it, 1)
                ));
            }
        }
        for dir in &undeclared {
            let rel = format!(
                "{}/",
                self.rel(&jenny::fs::join(&[td.as_str(), dir.as_str()]))
            );
            if dir == "." {
                t.error(format_args!(
                    "{rel} holds archives directly, and an archive belongs in a corpus's directory, testdata/<corpus>/.\nMove the archives into one, or delete them."
                ));
                continue;
            }
            t.error(format_args!(
                "{rel} holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus.\nDeclare a decl.Type with that Dir, or move or delete the archives."
            ));
        }

        let flaws = |name: &str| flaw_entries.contains_key(name);
        let properties = |name: &str| prop_entries.contains_key(name);
        // What the registries say of the file converters over each corpus,
        // read as strip reads them, to say which gaps lines keep it from
        // removing a section. And the converters whose entries in them,
        // owned or used, in a package with tests or not, differ on whether
        // the converter is a file converter. The check fails on the
        // registries that make them differ, by the converter's entries,
        // which it compares across the packages with tests, or by a
        // registry's own failure, in a package with none. Their fix may
        // change what strip reads, so the check's advice on which gaps
        // lines keep strip from a converter's via/ waits on them agreeing.
        let parsed: Vec<registry::Registry> = regs.into_iter().map(|g| g.reg).collect();
        let file_converters = registry::file_converters(&parsed);
        // converter → what its entries say of whether it is a file
        // converter
        let mut says: HashMap<&str, BTreeSet<bool>> = HashMap::new();
        for g in &parsed {
            for l in &g.converters {
                says.entry(&l.name).or_default().insert(l.file);
            }
        }
        let disputed: BTreeSet<&str> = says
            .into_iter()
            .filter(|(_, s)| s.len() > 1)
            .map(|(name, _)| name)
            .collect();
        let (no_names, no_converters) = (BTreeSet::new(), BTreeMap::new());
        for (corpus, files) in &archives {
            for file in files {
                self.check_archive(
                    t,
                    &jenny::fs::join(&[td.as_str(), corpus, file]),
                    &ArchiveContext {
                        corpus,
                        tests: claimed.get(corpus).unwrap_or(&no_names),
                        products: products.get(corpus).unwrap_or(&no_names),
                        file_converters: file_converters.get(corpus).unwrap_or(&no_converters),
                        disputed: &disputed,
                        perturbations: perturbations.get(corpus).unwrap_or(&no_names),
                        flaws: &flaws,
                        properties: &properties,
                    },
                );
            }
        }
    }
}

/// Words the failure of a name that two or more tests hold: who holds it,
/// why that fails, and the fix, which root_check's message gives in turn.
/// It returns "" for each when fewer hold it. `suites` are the packages
/// that own the name as a suite, `converters` those that own it as a
/// converter, and `users` those that use the converter. Each suite's owner
/// counts as one test, and each converter's owner as one. When no package
/// owns the converter, its users together count as one test, the one owning
/// the converter would make; when one does, they count for nothing. The fix
/// leaves one test of the name. Only a converter's owners are offered
/// hypercase.Use, and only when more than one owns the converter, since a
/// converter that one package owns has an owner it needs. Go:
/// duplicateTest, returning `(holders, why, fix)`.
fn duplicate_test(
    suites: &[String],
    converters: &[String],
    mut users: &[String],
) -> (String, &'static str, String) {
    if !converters.is_empty() {
        users = &[];
    }
    let mut n = suites.len() + converters.len();
    if !users.is_empty() {
        n += 1;
    }
    if n < 2 {
        return (String::new(), "", String::new());
    }
    // A converter owner that only reads the converter's product removes its
    // test with hypercase.Use, so that is how the fix says to remove one.
    let mut use_hint = String::new();
    if converters.len() > 1 {
        use_hint = format!(
            " Of {}, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own.",
            and_list(converters)
        );
    }
    if converters.is_empty() && users.is_empty() {
        (
            format!("owned by {}", pkgs_as(suites, "suite")),
            "Test names are unique per corpus root, and one package owns each test.",
            leave_one(n, "one of the suites", "the suites"),
        )
    } else if suites.is_empty() {
        (
            format!("owned by {}", pkgs_as(converters, "converter")),
            "Test names are unique per corpus root, and one package owns each test.",
            leave_one(n, "one of the converters", "the converters") + &use_hint,
        )
    } else if !converters.is_empty() {
        (
            format!(
                "owned by {}, and by {}",
                pkgs_as(suites, "suite"),
                pkgs_as(converters, "converter")
            ),
            "Converters share the suites' test names, which are unique per corpus root, and one package owns each test.",
            leave_one(n, "the suite or the converter", "the tests") + &use_hint,
        )
    } else {
        (
            format!(
                "owned by {}, and used by {}",
                pkgs_as(suites, "suite"),
                pkgs_as(users, "converter")
            ),
            "Converters share the suites' test names, which are unique per corpus root. No package owns the converter, and owning it would add a test of the name.",
            leave_one(
                n,
                "the suite or the converter",
                "the suites and the converter",
            ) + " To remove the converter, drop it from hypercase.Use in every package that uses it.",
        )
    }
}

/// Words the fix that leaves one of `n` tests of a name: of two, rename
/// or remove one, which `two` names; of more, every one but one, of those
/// `many` names. Go: leaveOne.
fn leave_one(n: usize, two: &str, many: &str) -> String {
    if n == 2 {
        return format!("Rename {two}, or remove one.");
    }
    format!("Rename or remove all but one of {many}.")
}

/// Names packages, and what each holds a test's name as: "./b as a
/// suite", ". and ./b, each as a converter". Go: pkgsAs.
fn pkgs_as(pkgs: &[String], kind: &str) -> String {
    if let [pkg] = pkgs {
        return format!("{pkg} as a {kind}");
    }
    format!("{}, each as a {kind}", and_list(pkgs))
}

/// Lowers a sentence's first letter, so another can lead it. Go:
/// lowerFirst, which lowers the first byte; every sentence it is given
/// starts with an ASCII letter.
fn lower_first(s: &str) -> String {
    let mut out = s[..1].to_ascii_lowercase();
    out.push_str(&s[1..]);
    out
}

/// A perturbation, by its corpus directory and its name. Go: trKey.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct TrKey {
    dir: String,
    name: String,
}

/// One registry's entry of a converter, and the registry's package. Go:
/// converterEntry.
struct ConverterEntry {
    pkg: String,
    converter: registry::Converter,
}

/// Shows a converter's path from a corpus, from the corpus to the
/// converter: `testdata/export/ → import → parse`. `converters` run from
/// the corpus. Go: route.
fn route(corpus: &str, converters: &[String], converter: &str) -> String {
    let mut s = format!("testdata/{corpus}/");
    for l in converters {
        s += " → ";
        s += l;
    }
    format!("{s} → {converter}")
}

impl Runner {
    /// Fails where a package that uses a converter reaches it from a corpus
    /// otherwise than the converter's owner does, so that the converter's
    /// cases the owner writes are the ones the user's cases past it are
    /// built through, as a corpus check reads them on a case's path. A
    /// converter with no owner, or two, has no one path to compare with,
    /// and root_check fails on it otherwise. `entries` are each converter's
    /// entries in the registries of the packages with tests, in the order
    /// of the packages, and `owners` each converter's owners among them.
    ///
    /// It fails once for each user, converter and corpus the user reaches
    /// the converter from otherwise than its owner: each failure is one
    /// conflict, whatever others share its cause. It states the conflict,
    /// and what must become true to end it, either way, and not the
    /// registrations that make it so: those depend on the converters and
    /// corpus types each package registers beside, and on the other
    /// packages that use them, and the maintainers choose the way. Go:
    /// usedPaths.
    fn used_paths(
        &self,
        t: &mut NodeRun<'_>,
        entries: &BTreeMap<String, Vec<ConverterEntry>>,
        owners: &BTreeMap<String, Vec<String>>,
    ) {
        for (name, entries) in entries {
            let [owner] = owners.get(name).map(Vec::as_slice).unwrap_or_default() else {
                continue;
            };
            // corpus → the owner's converters from it, from the corpus
            let mut owned: HashMap<&str, Vec<String>> = HashMap::new();
            for e in entries {
                if e.converter.owned {
                    for p in &e.converter.paths {
                        owned.insert(&p.corpus, reversed(&p.converters));
                    }
                }
            }
            for u in entries {
                if u.converter.owned {
                    continue;
                }
                for p in &u.converter.paths {
                    let mine = reversed(&p.converters);
                    match owned.get(p.corpus.as_str()) {
                        None => t.error(format_args!(
                            "the converter {name} is used by {} on the path {}, and {owner}, which owns it, doesn't run it over testdata/{}/, so no package writes its cases of that corpus's inputs, which {}'s cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either {owner} runs {name} over testdata/{}/ by that path, or {} doesn't reach {name} from testdata/{}/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale: run {}, which rewrites the registry of every package with tests.",
                            u.pkg,
                            route(&p.corpus, &mine, name),
                            p.corpus,
                            u.pkg,
                            p.corpus,
                            u.pkg,
                            p.corpus,
                            self.update_cmd()
                        )),
                        Some(theirs) if mine != *theirs => t.error(format_args!(
                            "the converter {name} is used by {} on the path {}, and {owner}, which owns it, runs it on the path {}, so no package writes the cases of {name} that {}'s cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either {} reaches {name} from testdata/{}/ by {owner}'s path, or {owner} by {}'s. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale: run {}, which rewrites the registry of every package with tests.",
                            u.pkg,
                            route(&p.corpus, &mine, name),
                            route(&p.corpus, theirs, name),
                            u.pkg,
                            u.pkg,
                            p.corpus,
                            u.pkg,
                            self.update_cmd()
                        )),
                        Some(_) => {}
                    }
                }
            }
        }
    }
}

/// A reversed copy of `s`. Go: reversed.
fn reversed(s: &[String]) -> Vec<String> {
    s.iter().rev().cloned().collect()
}

/// One field of a converter's registry entry that [`CONVERTER_FIELDS`]
/// compares: its key in the registry, and its value as the root-package
/// check shows it.
pub(crate) struct ConverterField {
    pub(crate) name: &'static str,
    pub(crate) value: fn(&registry::Converter) -> String,
}

/// The fields of a converter's registry entry that every registry that owns
/// or uses the converter records alike, each by its key in the registry and
/// as the root-package check shows it. Whether a package owns the converter
/// differs between them, and so may the corpora that reach it, and the
/// paths from them, where the owner runs the converter over each corpus a
/// user reaches it from, by the user's path, which root_check compares
/// apart. Go: converterFields.
pub(crate) const CONVERTER_FIELDS: &[ConverterField] = &[
    ConverterField {
        name: "description",
        value: |l| quote(&l.description),
    },
    ConverterField {
        name: "input",
        value: |l| l.input.clone(),
    },
    ConverterField {
        name: "product",
        value: |l| l.product.clone(),
    },
    ConverterField {
        name: "file",
        value: |l| l.file.to_string(),
    },
    ConverterField {
        name: "outputs",
        value: |l| outputs_entry(&l.outputs),
    },
    ConverterField {
        name: "productFiles",
        value: |l| outputs_entry(&l.product_files),
    },
];

/// Shows a registry's output declarations: each pattern, with its
/// description and what its inputs states. Go: outputsEntry.
fn outputs_entry(outs: &[registry::Output]) -> String {
    if outs.is_empty() {
        return "none".to_owned();
    }
    outs.iter()
        .map(|o| {
            format!(
                "{} {} (inputs: {})",
                o.pattern,
                quote(&o.description),
                o.inputs
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Words what the root-package check knows of a converter or perturbation
/// that no package owns, and that the registries of `pkgs`, which hold no
/// test file, record their packages own: why no test runs it, and the first
/// half of the fix, which the caller ends. Go: untestedOwners, returning
/// `(why, restore)`.
fn untested_owners(what: &str, pkgs: &[String]) -> (String, String) {
    if let [pkg] = pkgs {
        return (
            format!(
                "The registry of {pkg} records that its package owns the {what}, and {pkg} holds no {}, so no test runs the {what} there.",
                TEST_FILE.rust
            ),
            format!("Restore the tests of {pkg}, or delete its registry and"),
        );
    }
    (
        format!(
            "The registries of {} record that their packages own the {what}, and they hold no {}, so no test runs the {what} there.",
            and_list(pkgs),
            TEST_FILE.rust
        ),
        "Restore the tests of one of them and delete the others' registries, or delete all their registries and".to_owned(),
    )
}

/// How the root-package check names the raw input view, which a suite
/// that names a Corpus consumes, as a directory's type. Go: rawEntry.
const RAW_ENTRY: &str = "the raw input view, fs.FS, which a suite's Corpus names";

/// How the root-package check names a corpus type: its type and
/// description, and its perturbations, which every package that registers the
/// type lists alike. Go: typeEntry.
pub(crate) fn type_entry(ct: &registry::Type) -> String {
    let mut e = format!("{}: {}", ct.go_type, quote(&ct.description));
    for tr in &ct.perturbations {
        e += &format!(
            "; the perturbation {}: {}, gives [{}], keeps [{}]",
            tr.name,
            quote(&tr.description),
            tr.gives.join(" "),
            tr.keeps.join(" ")
        );
        if tr.probe {
            e += ", with a probe";
        }
    }
    e
}

/// What [`Runner::check_archive`] knows of an archive's corpus. Go:
/// checkArchive's parameters but the archive's path.
struct ArchiveContext<'a> {
    corpus: &'a str,
    /// The tests over the corpus.
    tests: &'a BTreeSet<String>,
    /// The file converters among `tests` that a registry owns, in a package
    /// with tests or not.
    products: &'a BTreeSet<String>,
    /// What the registries say of the tests over the corpus as strip
    /// reads them (see [`registry::file_converters`]).
    file_converters: &'a BTreeMap<String, bool>,
    /// The converters whose entries in the registries differ on whether
    /// they are file converters.
    disputed: &'a BTreeSet<&'a str>,
    /// The corpus type's perturbations.
    perturbations: &'a BTreeSet<String>,
    /// Whether a registry lists a flaw of the name.
    flaws: &'a dyn Fn(&str) -> bool,
    /// Whether a registry lists a property of the name.
    properties: &'a dyn Fn(&str) -> bool,
}

/// Sections no registry claims, as [`Runner::check_archive`] groups them:
/// a test's outputs and a file converter's product, in any case, and a
/// perturbation's variant, whole, when no corpus type lists the perturbation.
/// Go: checkArchive's claim.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Claim {
    what: String,
    /// Why no registry claims them.
    why: String,
    /// The flag that limits hypercase strip to them, or "" where strip
    /// would refuse the flag.
    strip: String,
    /// What names them.
    whose: String,
    /// The converter, for a claim of a file converter's product.
    converter: String,
}

/// A claim of the sections of the test named test, of which `fact` says why
/// no registry claims them, and `register` what to do if one should. A name
/// that breaks the naming rule, by [`valid_name`], no test or converter can
/// have, and hypercase strip refuses it as --test, so such a claim has no
/// register and no strip. Go: checkArchive's testClaim.
fn test_claim(
    what: String,
    fact: String,
    register: &str,
    test: &str,
    whose: String,
    converter: &str,
) -> Claim {
    if !valid_name(test) {
        return Claim {
            what,
            why: format!(
                "{fact}, and none can, since the name breaks the naming rule: {NAME_RULE}"
            ),
            strip: String::new(),
            whose,
            converter: converter.to_owned(),
        };
    }
    Claim {
        what,
        why: format!("{fact}.\n{register}"),
        strip: format!("--test {test}"),
        whose,
        converter: converter.to_owned(),
    }
}

impl Runner {
    /// Reports the problems of the archive `p` as a whole, with what `cx`
    /// knows of its corpus. Go: checkArchive.
    fn check_archive(&self, t: &mut NodeRun<'_>, p: &str, cx: &ArchiveContext<'_>) {
        let rel = self.rel(p);
        let corpus = cx.corpus;
        // An archive hypercase strip refuses by its path runs no case, and
        // strip strips none of its sections, so the check reports that
        // alone.
        // Go's filepath.ToSlash, the identity on Unix.
        if let Some(e) = walk::archive_path(&must_rel(&self.corpus_root, p)) {
            t.error(format_args!(
                "{rel} is no archive a run reads: {}.\n{}.",
                e.reason, e.fix
            ));
            return;
        }
        let data = match osfs::read_file(p) {
            Ok(data) => data,
            Err(err) => {
                t.error(format_args!("reading {rel}: {}", err));
                return;
            }
        };
        let raw = archive::parse(&data);
        let a = match raw.check() {
            Ok(a) => a,
            Err(ps) => {
                t.error(format_args!(
                    "{rel} has problems of form, so none of its cases run, and no update writes it:\n{}\nFix the archive by hand.",
                    problem_list(&ps)
                ));
                return;
            }
        };
        let ps = raw.description();
        if !ps.is_empty() {
            t.error(format_args!(
                "{rel}: {}\nWrite the input's description, in prose, as the archive's comment, the text before its first section.",
                problem_lines(&ps)
            ));
        }
        let ps = raw.variant_descriptions();
        if !ps.is_empty() {
            t.error(format_args!(
                "{rel}: {}\nWrite each variant's description, in prose, in its about section.",
                problem_lines(&ps)
            ));
        }
        if !archive::placed(&data) {
            t.error(format_args!(
                "{rel} has update-written sections out of their place.\nRun {} to put them in place.",
                self.update_cmd()
            ));
        }
        let stated = |t: &mut NodeRun<'_>, section: &str, names: &[String]| {
            for name in names {
                if !(cx.flaws)(name) {
                    t.error(format_args!(
                        "{rel}: {section} states {name}, and no registry under {} lists a flaw of that name.\nDeclare the flaw, or correct the line.",
                        self.root_name()
                    ));
                }
            }
        };
        let stated_properties = |t: &mut NodeRun<'_>, section: &str, stmts: &[Statement]| {
            for st in stmts {
                if !(cx.properties)(&st.property) {
                    t.error(format_args!(
                        "{rel}: {section} states {st}, and no registry under {} lists a property of that name.\nDeclare the property, or correct the line.",
                        self.root_name()
                    ));
                }
            }
        };
        let marked = |t: &mut NodeRun<'_>, section: &str, gaps: &[Gap]| {
            for g in gaps {
                if !g.perturbation.is_empty() && !cx.perturbations.contains(&g.perturbation) {
                    t.error(format_args!(
                        "{rel}: {section}, line {}, names perturbation/{}, and no corpus type of testdata/{corpus}/ lists a perturbation of that name.\nList the perturbation, or remove the line.",
                        g.line, g.perturbation
                    ));
                } else if !cx.tests.contains(&g.test) {
                    t.error(format_args!(
                        "{rel}: {section}, line {}, names {}, and no registry has a test of that name over the corpus {corpus}.\nRegister the test, or remove the line.",
                        g.line, g.test
                    ));
                }
            }
        };
        stated(t, FLAWS, &a.flaws());
        stated_properties(t, PROPERTIES, &a.properties());
        marked(t, GAPS, &a.gaps());
        for v in a.variants() {
            stated(t, &format!("{}{FLAWS}", v.prefix()), &v.flaws);
            stated_properties(t, &format!("{}{PROPERTIES}", v.prefix()), &v.properties);
            marked(t, &format!("{}{GAPS}", v.prefix()), &v.gaps);
        }

        let mut unclaimed: HashMap<Claim, Vec<String>> = HashMap::new();
        // The gaps lines that keep strip from removing a claim's sections,
        // as strip reads the archive's cases, knowing what the registries
        // say of the tests over the corpus.
        let mut kept: HashMap<Claim, Vec<String>> = HashMap::new();
        let marks = cases::marks(&a);
        // Go: appending to unclaimed, then keep.
        let mut add = |c: Claim, section: &str| {
            if let Some(l) = strip_keeps(&marks, section, cx.file_converters) {
                let ls = kept.entry(c.clone()).or_default();
                if !ls.contains(&l) {
                    ls.push(l);
                }
            }
            unclaimed.entry(c).or_default().push(section.to_owned());
        };
        for s in &raw.sections {
            let (case, rest) = split_input(&s.name);
            if let Some((InputKind::Perturbation, name)) = case
                && !cx.perturbations.contains(name)
            {
                // archive::check refuses a perturbation's name that breaks the
                // naming rule, so strip takes this one as --perturbation.
                let c = Claim {
                    what: format!("{PERTURBATION}/{name}"),
                    why: format!(
                        "no corpus type of testdata/{corpus}/ lists a perturbation named {name}.\nIf a perturbation should make the variant, list it in its corpus type's Perturbations"
                    ),
                    strip: format!("--perturbation {name}"),
                    whose: format!("the sections under perturbation/{name}/"),
                    converter: String::new(),
                };
                add(c, &s.name);
                continue;
            }
            if let Some(out) = rest.strip_prefix(&format!("{OUT}/")) {
                let (test, _) = out.split_once('/').unwrap_or((out, ""));
                if !cx.tests.contains(test) {
                    let c = test_claim(
                        test.to_owned(),
                        format!("no test named {test} runs over the corpus {corpus}"),
                        "If a test should write them, register the test",
                        test,
                        format!("{test}'s sections"),
                        "",
                    );
                    add(c, &s.name);
                }
            }
            if let Some(via) = rest.strip_prefix(&format!("{VIA}/")) {
                let (l, _) = via.split_once('/').unwrap_or((via, ""));
                if !cx.products.contains(l) {
                    let c = test_claim(
                        format!("{VIA}/{l}"),
                        format!("no file converter named {l} runs over the corpus {corpus}"),
                        "If a file converter should write them, register it",
                        l,
                        format!("{l}'s sections"),
                        l,
                    );
                    add(c, &s.name);
                }
            }
        }
        // No two claims share their `what`, so the order by it is the one
        // Go's sort, which isn't stable, gives too.
        let mut claims: Vec<&Claim> = unclaimed.keys().collect();
        claims.sort_by(|a, b| a.what.cmp(&b.what));
        let none = Vec::new();
        for c in claims {
            let sections = and_list(&unclaimed[c]);
            let ls = kept.get(c).unwrap_or(&none);
            if c.strip.is_empty() {
                t.error(format_args!(
                    "{rel}: no registry claims {sections}: {}.\n{} leaves them in place. Delete them by hand, or run {} at the {}: with no flags, it removes every section an update writes but those of cases a gaps line marks, from every archive under {}, and the registries and findings files of the root, and lists what it leaves. Then run {} until it changes nothing, and read what it reports.",
                    c.why,
                    self.update_cmd(),
                    self.strip_cmd(""),
                    ROOT.rust,
                    self.root_name(),
                    self.update_cmd()
                ));
                continue;
            }
            // Whether a gaps line keeps strip from removing a converter's
            // product turns on whether the converter is a file converter,
            // so while the registries differ on that, the advice waits on
            // them.
            if !ls.is_empty() && cx.disputed.contains(c.converter.as_str()) {
                let keeps = if let [l] = ls.as_slice() {
                    format!("{l}, which marks a case of theirs, keeps")
                } else {
                    format!("{}, which mark cases of theirs, keep", and_list(ls))
                };
                t.error(format_args!(
                    "{rel}: no registry claims {sections}: {}. If not, first settle whether {} is a file converter, on which the registries differ, as the check's failures on them say, then run the check again: until they agree, it can't tell whether {keeps} strip from removing them.",
                    c.why, c.converter
                ));
                continue;
            }
            let first = match ls.as_slice() {
                [] => String::new(),
                [l] => format!(
                    "remove {l}, which marks a case of theirs, so that strip removes them; then "
                ),
                _ => format!(
                    "remove {}, which mark cases of theirs, so that strip removes them; then ",
                    and_list(ls)
                ),
            };
            t.error(format_args!(
                "{rel}: no registry claims {sections}: {}. If not, {first}run {} at the {}. It removes {} from every archive under {}, but those of cases a gaps line marks, and lists what it leaves. Then run {} until it changes nothing, and read what it reports.",
                c.why,
                self.strip_cmd(&c.strip),
                ROOT.rust,
                c.whose,
                self.root_name(),
                self.update_cmd()
            ));
        }
    }
}

/// The gaps line that keeps hypercase strip, run without --gaps, from
/// removing an archive's section, as strip reads the archive's cases: the
/// line that marks the case the section is part of, or `None` when none
/// does. `marks` are the cases the archive's gaps lines mark, and
/// `file_converters` says which tests over its corpus are file converters.
/// Go: stripKeeps, returning `(string, bool)`.
fn strip_keeps(
    marks: &BTreeMap<cases::Case, cases::Mark>,
    section: &str,
    file_converters: &BTreeMap<String, bool>,
) -> Option<String> {
    let c = cases::of(section)?;
    if !cases::part(section, file_converters) {
        return None;
    }
    let m = marks.get(&c)?;
    Some(format!("{} line {}", m.gaps, m.line))
}

impl Runner {
    /// Names a package by its directory, relative to the workspace root:
    /// `.`, `./format`. Go: pkgName, which names it as go test does.
    pub(crate) fn pkg_name(&self, dir: &str) -> String {
        let rel = self.rel(dir);
        if rel != "." {
            return format!("./{rel}");
        }
        ".".to_owned()
    }
}

/// `target` relative to `base`, or `target` itself where it can't be made
/// relative. Go: mustRel.
pub(crate) fn must_rel(base: &str, target: &str) -> String {
    osfs::rel(base, target).unwrap_or_else(|_| target.to_owned())
}

#[cfg(test)]
mod rootcheck_fields_test;
