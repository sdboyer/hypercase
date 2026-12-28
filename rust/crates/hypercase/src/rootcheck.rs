// Ported from github.com/sdboyer/hypercase/rootcheck.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::archive::{
    self, CaseId, DIFFERENCES, FLAWS, GAPS, Gap, InputId, InputKind, Member, NAME_RULE, OUT,
    PERTURBATION, PROPERTIES, Statement, TestId, VARIANT, VIA, parse_member, valid_name,
};
use crate::harness::NodeRun;
use crate::internal::crosscheck::langs;
use crate::internal::root as introot;
use crate::internal::{cases, diff, osfs, registry, walk};
use crate::perturbations::trim_newline;
use crate::run::{Runner, and_list, problem_lines, problem_list};
use crate::toolchain::ROOT;

impl Runner {
    /// The root-package check: from the corpus root's registries, merged as
    /// `d`, and every archive in the directories they declare, it reports
    /// what no test owns, and the problems of an archive as a whole. It
    /// reads only files on disk and runs nothing, so its result doesn't
    /// depend on which packages ran, or in what order. It reads the
    /// registries of every language, and keys what it reports by name and
    /// language: each language registers the check in one package, and
    /// gives each property one predicate. Go: rootCheck.
    pub(crate) fn root_check(&self, t: &mut NodeRun<'_>, d: &registry::Declared) {
        // language → the packages whose registries of that language
        // register the check
        let mut root_pkgs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        // (property, language) → the hypotheses whose predicates classify
        // it, each as "the hypothesis <name> in <package>"
        let mut predicates: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
        for g in &d.regs {
            let pkg = self.pkg_name(&self.under_root(g.package.dir()));
            let l = g.lang.as_str();
            if g.registry.root_package {
                root_pkgs.entry(l).or_default().push(pkg.clone());
            }
            for c in g.registry.checks.iter().flatten() {
                if let Some(h) = &c.hypothesis
                    && h.predicate.is_some()
                {
                    predicates
                        .entry((h.property.as_str(), l))
                        .or_default()
                        .push(format!("the hypothesis {} in {pkg}", c.name));
                }
            }
        }
        for (l, ps) in &root_pkgs {
            if ps.len() > 1 {
                t.error(format_args!(
                    "{}, each in a {l} registry, register the root-package check for {}. It runs once per corpus root in each language.\nRegister it in one package of the language.",
                    and_list(ps),
                    self.root_name()
                ));
            }
        }
        for c in &d.tests {
            if c.owner.is_some() || c.uses.is_empty() {
                continue;
            }
            let users: Vec<String> = c
                .uses
                .iter()
                .map(|u| self.pkg_name(&self.under_root(u.reg.package.dir())))
                .collect();
            t.error(format_args!(
                "the converter {} is used by {}, and no package owns it, so its error is recorded nowhere.\nOwn the converter in one of them: give it to hypercase.Own in place of hypercase.Use.",
                c.id,
                and_list(&users)
            ));
        }
        for ((name, l), hs) in &predicates {
            if hs.len() > 1 {
                t.error(format_args!(
                    "{}, each in a {l} registry, classify inputs by a predicate for the property {name}. A corpus root has one predicate per property in each language, so an input's polarity is one fact in each.\nGive the predicate to one hypothesis, and let the others classify by statements.",
                    and_list(hs)
                ));
            }
        }
        self.used_paths(t, d);

        // The archives, as walk::inputs lists each declared corpus's
        // directory, and the other directories with archives in them, as
        // hypercase strip walks them. A corpus root with no testdata/ has
        // none. A symbolic link under testdata/ fails the check, which lists
        // no corpus's directory while there is one, so as to read none
        // through it.
        let declared: BTreeSet<String> = d.corpora.iter().map(|c| c.dir.clone()).collect();
        let td = self.abs(&self.root.testdata());
        // corpus → its inputs
        let mut archives: BTreeMap<String, Vec<walk::Input>> = BTreeMap::new();
        // directories, relative to td
        let mut undeclared: BTreeSet<String> = BTreeSet::new();
        let mut linked = false;
        if !osfs::lstat(&td).is_err_and(|err| err.is_not_exist()) {
            let (outside, links, err) = walk::archives_outside(&td, &self.others, &declared);
            if let Some(err) = err {
                t.error(format_args!("reading {}: {}", self.rel(&td), err));
            }
            for p in &outside {
                // Go's filepath.ToSlash, the identity on Unix.
                undeclared.insert(must_rel(&td, &jenny::fs::dir(p)));
            }
            if !links.is_empty() {
                let (reason, it) = walk::link_reason(&td, &links, &|p| self.rel(p));
                t.error(format_args!(
                    "{reason}.\n{}.",
                    walk::LINK_FIX.replacen("%s", it, 1)
                ));
                linked = true;
            }
        }
        for c in &d.corpora {
            if linked {
                break;
            }
            let dir = introot::corpus(&c.dir);
            match walk::inputs(&self.root_fs(), &dir, false) {
                Ok(inputs) => {
                    archives.insert(c.dir.clone(), inputs);
                }
                Err(err) => match err.find::<walk::EntryError>() {
                    Some(e) if e.reason.is_empty() => t.error(format_args!(
                        "{} is a temp file left by a write that was cut short.\n{}.",
                        self.in_root(&e.path),
                        e.fix
                    )),
                    Some(e) => t.error(format_args!(
                        "{} is no archive a run reads: {}.\n{}.",
                        self.in_root(&e.path),
                        e.reason,
                        e.fix
                    )),
                    None => t.error(format_args!("reading {}: {err}", self.in_root(&dir))),
                },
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
        for c in &d.corpora {
            let Some(inputs) = archives.get(&c.dir) else {
                continue;
            };
            // The tests packages own over the corpus, the file converters
            // among them, what the registries say of the file converters
            // over it, as strip reads them, to say which gaps keep it from
            // removing a section, and the variants of its perturbations.
            let mut tests = BTreeSet::new();
            let mut products = BTreeSet::new();
            for o in d.owned(&c.dir) {
                tests.insert(o.id.clone());
                if o.converter().is_some_and(|l| l.file) {
                    products.insert(o.id.clone());
                }
            }
            let variants: BTreeSet<InputId> =
                c.perturbations.iter().map(|tr| tr.id.clone()).collect();
            let file_converters = d.file_converters(&c.dir);
            for input in inputs {
                self.check_archive(
                    t,
                    &self.under_root(&input.path),
                    &ArchiveContext {
                        corpus: c,
                        name: &input.name,
                        tests: &tests,
                        products: &products,
                        file_converters: &file_converters,
                        variants: &variants,
                        declared: d,
                    },
                );
            }
        }
    }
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
    /// converter with no owner has no path to compare with, and root_check
    /// fails on it otherwise.
    ///
    /// It fails once for each user, converter and corpus the user reaches
    /// the converter from otherwise than its owner: each failure is one
    /// conflict, whatever others share its cause. It states the conflict,
    /// and what must become true to end it, either way, and not the
    /// registrations that make it so: those depend on the converters and
    /// corpus types each package registers beside, and on the other
    /// packages that use them, and the maintainers choose the way. Go:
    /// usedPaths.
    fn used_paths(&self, t: &mut NodeRun<'_>, d: &registry::Declared) {
        for c in &d.tests {
            let (Some(owner_reg), Some(l)) = (&c.owner, c.converter()) else {
                continue;
            };
            let name = c.id.name();
            let owner = self.pkg_name(&self.under_root(owner_reg.package.dir()));
            // corpus → the owner's converters from it, from the corpus
            let owned: HashMap<&str, Vec<String>> = l
                .paths
                .iter()
                .map(|p| (p.corpus.as_str(), reversed(&p.converters)))
                .collect();
            for u in &c.uses {
                let user = self.pkg_name(&self.under_root(u.reg.package.dir()));
                for p in &u.converter.paths {
                    let mine = reversed(&p.converters);
                    match owned.get(p.corpus.as_str()) {
                        None => t.error(format_args!(
                            "the converter {} is used by {user} on the path {}, and {owner}, which owns it, doesn't run it over testdata/{}/, so no package writes its cases of that corpus's inputs, which {user}'s cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either {owner} runs {name} over testdata/{}/ by that path, or {user} doesn't reach {name} from testdata/{}/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale. {}",
                            c.id,
                            route(&p.corpus, &mine, name),
                            p.corpus,
                            p.corpus,
                            p.corpus,
                            registry::rewrite(&[owner_reg.clone(), u.reg.clone()])
                        )),
                        Some(theirs) if mine != *theirs => t.error(format_args!(
                            "the converter {} is used by {user} on the path {}, and {owner}, which owns it, runs it on the path {}, so no package writes the cases of {name} that {user}'s cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either {user} reaches {name} from testdata/{}/ by {owner}'s path, or {owner} by {user}'s. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale. {}",
                            c.id,
                            route(&p.corpus, &mine, name),
                            route(&p.corpus, theirs, name),
                            p.corpus,
                            registry::rewrite(&[owner_reg.clone(), u.reg.clone()])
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

/// What [`Runner::check_archive`] knows of an archive's corpus. Go:
/// checkArchive's parameters but the archive's path.
struct ArchiveContext<'a> {
    corpus: &'a registry::Corpus,
    /// The archive's name in the corpus.
    name: &'a str,
    /// The tests packages own over the corpus, each in the language of the
    /// registry that records it.
    tests: &'a BTreeSet<TestId>,
    /// The file converters among `tests`.
    products: &'a BTreeSet<TestId>,
    /// What the registries say of the tests over the corpus as strip reads
    /// them (see [`registry::Declared::file_converters`]).
    file_converters: &'a BTreeMap<TestId, bool>,
    /// The variants of the corpus type's perturbations, one per
    /// perturbation in the language of each registry that lists it.
    variants: &'a BTreeSet<InputId>,
    /// The corpus root's registries, whose flaws and properties the
    /// archive may state, and which say what runs over the corpus, as
    /// [`Runner::compare_langs`] compares it.
    declared: &'a registry::Declared,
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
}

/// A claim of the sections of `test`, of which `fact` says why no registry
/// claims them, and `register` what to do if one should. A test
/// [`parse_test_id`](archive::parse_test_id) refuses no test or converter
/// can be, and hypercase strip refuses it as --test, so such a claim has no
/// register and no strip. Go: checkArchive's testClaim.
fn test_claim(what: String, fact: String, register: &str, test: &TestId, whose: String) -> Claim {
    if !test.valid() {
        let mut why = format!("the name breaks the naming rule: {NAME_RULE}");
        // The archive's check refuses a language that breaks the naming
        // rule, so a name the rule accepts is a reserved one.
        if valid_name(test.name()) {
            why = format!(
                "the name {} is reserved: an input's subtests name its variants {VARIANT}/<name> and {PERTURBATION}/<name>/<lang>",
                test.name()
            );
        }
        return Claim {
            what,
            why: format!("{fact}, and none can, since {why}"),
            strip: String::new(),
            whose,
        };
    }
    Claim {
        what,
        why: format!("{fact}.\n{register}"),
        strip: format!("--test {test}"),
        whose,
    }
}

impl Runner {
    /// Reports the problems of the archive `p` as a whole, with what `cx`
    /// knows of its corpus. Go: checkArchive.
    fn check_archive(&self, t: &mut NodeRun<'_>, p: &str, cx: &ArchiveContext<'_>) {
        let rel = self.rel(p);
        let corpus = cx.corpus.dir.as_str();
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
                if cx.declared.flaw(name).is_none() {
                    t.error(format_args!(
                        "{rel}: {section} states {name}, and no registry under {} lists a flaw of that name.\nDeclare the flaw, or correct the line.",
                        self.root_name()
                    ));
                }
            }
        };
        let stated_properties = |t: &mut NodeRun<'_>, section: &str, stmts: &[Statement]| {
            for st in stmts {
                if cx.declared.property(&st.property).is_none() {
                    t.error(format_args!(
                        "{rel}: {section} states {st}, and no registry under {} lists a property of that name.\nDeclare the property, or correct the line.",
                        self.root_name()
                    ));
                }
            }
        };
        let marked = |t: &mut NodeRun<'_>, section: &str, gaps: &[Gap]| {
            for g in gaps {
                if !g.perturbation.is_base() && !cx.variants.contains(&g.perturbation) {
                    t.error(format_args!(
                        "{rel}: {section}, line {}, names {}, and no corpus type of testdata/{corpus}/ in a {} registry lists a perturbation named {}.\nList the perturbation, or remove the line.",
                        g.line,
                        g.perturbation,
                        g.perturbation.lang(),
                        g.perturbation.name()
                    ));
                } else if !g.marks_variant() && !cx.tests.contains(&g.test) {
                    t.error(format_args!(
                        "{rel}: {section}, line {}, names {}, and no {} registry has a test named {} over the corpus {corpus}.\nRegister the test, or remove the line.",
                        g.line,
                        g.test,
                        g.test.lang(),
                        g.test.name()
                    ));
                }
            }
        };
        // differ refuses a line of a differences section that names a test
        // no registry has over the corpus, in its language, as marked
        // refuses a gap's: the line names no cases to compare.
        let differ = |t: &mut NodeRun<'_>, section: &str, ds: &[archive::Difference]| {
            for l in ds {
                for id in &l.tests {
                    if !cx.tests.contains(id) {
                        t.error(format_args!(
                            "{rel}: {section}, line {}, names {}, and no {} registry has a test named {} over the corpus {corpus}.\nRegister the test, or remove the line.",
                            l.line,
                            id,
                            id.lang(),
                            id.name()
                        ));
                    }
                }
            }
        };
        stated(t, FLAWS, &a.flaws());
        stated_properties(t, PROPERTIES, &a.properties());
        marked(t, GAPS, &a.gaps());
        differ(t, DIFFERENCES, &a.differences());
        for v in a.variants() {
            stated(t, &v.id.section(FLAWS).to_string(), &v.flaws);
            stated_properties(t, &v.id.section(PROPERTIES).to_string(), &v.properties);
            marked(t, &v.id.section(GAPS).to_string(), &v.gaps);
            differ(t, &v.id.section(DIFFERENCES).to_string(), &v.differences);
        }

        let mut unclaimed: HashMap<Claim, Vec<String>> = HashMap::new();
        // The gaps that keep strip from removing a claim's sections,
        // as strip reads the archive's cases, knowing what the registries
        // say of the tests over the corpus.
        let mut kept: HashMap<Claim, Vec<String>> = HashMap::new();
        let marks = cases::marks(&a);
        self.compare_langs(t, &rel, &a, cx);
        // Go: appending to unclaimed, then keep.
        let mut add = |c: Claim, m: &Member| {
            if let Some(l) = strip_keeps(&marks, m, cx.file_converters) {
                let ls = kept.entry(c.clone()).or_default();
                if !ls.contains(&l) {
                    ls.push(l);
                }
            }
            unclaimed.entry(c).or_default().push(m.to_string());
        };
        for s in &raw.sections {
            // The archive's check passed, so every section's name parses.
            let m = parse_member(&s.name).expect("a checked archive's section names parse");
            let input = m.input();
            if input.kind() == Some(InputKind::Perturbation) && !cx.variants.contains(input) {
                // archive::check refuses a perturbation's name, or language,
                // that breaks the naming rule, so strip takes this one as
                // --perturbation.
                let c = Claim {
                    what: input.to_string(),
                    why: format!(
                        "no corpus type of testdata/{corpus}/ in a {} registry lists a perturbation named {}.\nIf a perturbation should make the variant, list it in its corpus type's Perturbations",
                        input.lang(),
                        input.name()
                    ),
                    strip: format!("--perturbation {}", input.name_and_lang()),
                    whose: format!("the sections under {}", input.prefix()),
                };
                add(c, &m);
                continue;
            }
            let test = m.test();
            if m.top() == OUT && !cx.tests.contains(test) {
                let c = test_claim(
                    test.to_string(),
                    format!(
                        "no {} test named {} runs over the corpus {corpus}",
                        test.lang(),
                        test.name()
                    ),
                    "If a test should write them, register the test",
                    test,
                    format!("{test}'s sections"),
                );
                add(c, &m);
            } else if m.top() == VIA && !cx.products.contains(test) {
                // A claim of a converter's product sorts by
                // via/<converter>/<lang>.
                let what = InputId::BASE.via_dir(test);
                let c = test_claim(
                    what.trim_end_matches('/').to_owned(),
                    format!(
                        "no {} file converter named {} runs over the corpus {corpus}",
                        test.lang(),
                        test.name()
                    ),
                    "If a file converter should write them, register it",
                    test,
                    format!("{test}'s sections"),
                );
                add(c, &m);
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
                    "{rel}: no registry claims {sections}: {}.\n{} leaves them in place. Delete them by hand, or run {} at the {}: with no flags, it removes every section an update writes but those of cases and variants a gap marks, from every archive under {}, and the registries and findings files of the root, and lists what it leaves. Then {} until nothing changes, and read what each run reports.",
                    c.why,
                    self.update_cmd(),
                    self.strip_cmd(""),
                    ROOT.rust,
                    self.root_name(),
                    self.root_updates(cx.declared)
                ));
                continue;
            }
            let first = match ls.as_slice() {
                [] => String::new(),
                [l] => format!(
                    "remove {l}, which marks a case or a variant of theirs, so that strip removes them; then "
                ),
                _ => format!(
                    "remove {}, which mark cases or variants of theirs, so that strip removes them; then ",
                    and_list(ls)
                ),
            };
            t.error(format_args!(
                "{rel}: no registry claims {sections}: {}. If not, {first}run {} at the {}. It removes {} from every archive under {}, but those of cases and variants a gap marks, and lists what it leaves. Then {} until nothing changes, and read what each run reports.",
                c.why,
                self.strip_cmd(&c.strip),
                ROOT.rust,
                c.whose,
                self.root_name(),
                self.root_updates(cx.declared)
            ));
        }
    }

    /// Fails where two languages commit different files, in the archive `a`, at
    /// `rel`, of the name and in the corpus `cx` gives, for what is one in
    /// every language, as [`langs::compare`] compares them by the registries
    /// `cx` gives. A test of one name is one test, so each of its cases commits
    /// the same files in every language. A perturbation of one name is one
    /// perturbation, so it makes the same variant of each input in every
    /// language, or declines it alike, with the same reason. It reports each
    /// side that differs from the first side it compares, file by file, a file
    /// one of them commits and the other doesn't among them, so a variant one
    /// language makes and another declines differs. It compares the sides
    /// written that no gap marks, so a side a gap marks is left out, and a
    /// comparison that leaves fewer than two, which the gap exempts, reports
    /// none; but where a gap that marks a perturbation's variant is closed, as
    /// [`langs::Comparison::closed`] judges it, it fails, since the variant the
    /// gap says is wrong is the same as the others. A difference between two
    /// cases that a line of the input's differences section names fails
    /// nothing, since the line says it is by design; but the line fails where
    /// the two cases commit the same files, as [`langs::Comparison::stale`]
    /// judges it, since the difference is gone. It runs in normal runs only,
    /// as the root-package check does, so an update, which writes only its own
    /// language's files, never fails on it. Go: compareLangs.
    fn compare_langs(
        &self,
        t: &mut NodeRun<'_>,
        rel: &str,
        a: &archive::CheckedArchive,
        cx: &ArchiveContext<'_>,
    ) {
        let addr = |x: &langs::Side<'_>| CaseId::new(&cx.corpus.dir, cx.name, &x.input, &x.test);
        for cn in langs::compare(cx.declared, cx.corpus, a.archive()) {
            for l in cn.stale() {
                let (x, y) = (&cn.sides[l.sides[0]], &cn.sides[l.sides[1]]);
                t.error(format_args!(
                    "{rel}: {}, line {}, says {} and {} differ by design, and they commit the same files: the difference is gone.\nRemove the line.",
                    x.input.section(DIFFERENCES),
                    l.line.line,
                    addr(x),
                    addr(y)
                ));
            }
            for df in cn.differences() {
                if df.by_design.is_some() {
                    continue;
                }
                let (x, y) = (&cn.sides[df.against], &cn.sides[df.of]);
                // A line for each file one of them commits and the other
                // doesn't, and a diff for each both commit whose bytes
                // differ.
                let mut lines = Vec::new();
                for f in &df.files {
                    let (xs, ys) = (x.section(f), y.section(f));
                    match (x.files.get(f), y.files.get(f)) {
                        (_, None) => lines.push(format!("{xs} is committed, and {ys} isn't.")),
                        (None, _) => lines.push(format!("{ys} is committed, and {xs} isn't.")),
                        (Some(xd), Some(yd)) => lines.push(format!(
                            "{xs} and {ys} differ (-{} +{}):\n{}",
                            x.lang(),
                            y.lang(),
                            trim_newline(&diff::lines(xd, yd))
                        )),
                    }
                }
                if x.test.is_zero() {
                    t.error(format_args!(
                        "{rel}: {} and {} are different variants.\n{}\nA perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: {}'s is {}, and {}'s is {}.",
                        addr(x),
                        addr(y),
                        lines.join("\n"),
                        x.lang(),
                        x.reg.registry.update,
                        y.lang(),
                        y.reg.registry.update
                    ));
                    continue;
                }
                // No differences section marks the cases on a
                // perturbation's variants, so the message offers none.
                if x.input.kind() == Some(InputKind::Perturbation) {
                    t.error(format_args!(
                        "{rel}: {} and {} commit different files.\n{}\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: {}'s is {}, and {}'s is {}.",
                        addr(x),
                        addr(y),
                        lines.join("\n"),
                        x.lang(),
                        x.reg.registry.update,
                        y.lang(),
                        y.reg.registry.update
                    ));
                    continue;
                }
                t.error(format_args!(
                    "{rel}: {} and {} commit different files.\n{}\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: {}'s is {}, and {}'s is {}. If the cases differ by design, say so in a line of {} instead: {} {} <doc> <why>, with the document that says why.",
                    addr(x),
                    addr(y),
                    lines.join("\n"),
                    x.lang(),
                    x.reg.registry.update,
                    y.lang(),
                    y.reg.registry.update,
                    x.input.section(DIFFERENCES),
                    x.test,
                    y.test
                ));
            }
            let closed = cn.closed();
            if closed.is_empty() {
                continue;
            }
            // the variants written that no gap marks
            let others: Vec<String> = cn
                .sides
                .iter()
                .filter(|y| y.written && !y.marked)
                .map(|y| addr(y).to_string())
                .collect();
            let marks = cases::marks(a);
            for i in closed {
                let x = &cn.sides[i];
                let m = &marks[&cases::Case {
                    input: x.input.clone(),
                    test: TestId::ZERO,
                }];
                t.error(format_args!(
                    "{rel}: {}, line {}, marks {}, which is the same variant as {}: the gap is closed.\nRemove the line.",
                    m.gaps,
                    m.line,
                    addr(x),
                    and_list(&others)
                ));
            }
        }
    }

    /// Says to run the updates that write the registries of the corpus
    /// root, `d`'s, after hypercase strip removes them: the package's own
    /// update, whose registry a normal run may not have yet, then each other
    /// update `d`'s registries record. Go: rootUpdates.
    fn root_updates(&self, d: &registry::Declared) -> String {
        let mut us = vec![self.own_update()];
        for u in registry::updates(&d.regs) {
            if !us.contains(&u) {
                us.push(u);
            }
        }
        registry::run_updates(&us)
    }
}

/// The gap that keeps hypercase strip, run without --gaps, from
/// removing an archive's section, as strip reads the archive's cases: the
/// line that marks the case the section is part of, or `None` when none
/// does. `marks` are the cases the archive's gaps mark, and
/// `file_converters` says which tests over its corpus are file converters.
/// Go: stripKeeps, returning `(string, bool)`.
fn strip_keeps(
    marks: &BTreeMap<cases::Case, cases::Mark>,
    m: &Member,
    file_converters: &BTreeMap<TestId, bool>,
) -> Option<String> {
    let c = cases::of(m)?;
    if !cases::part(m, file_converters) {
        return None;
    }
    let mark = marks.get(&c)?;
    Some(format!("the gap on line {} of {}", mark.line, mark.gaps))
}

impl Runner {
    /// Names a package by its directory, relative to the workspace root:
    /// `.`, `./format`, and `../rust` for one outside the workspace. Go:
    /// pkgName, which names it as go test does.
    pub(crate) fn pkg_name(&self, dir: &str) -> String {
        let rel = self.rel(dir);
        if rel == "." || rel == ".." || rel.starts_with("../") {
            return rel;
        }
        format!("./{rel}")
    }
}

/// `target` relative to `base`, or `target` itself where it can't be made
/// relative. Go: mustRel.
pub(crate) fn must_rel(base: &str, target: &str) -> String {
    osfs::rel(base, target).unwrap_or_else(|_| target.to_owned())
}
