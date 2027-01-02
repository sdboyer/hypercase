// Ported from github.com/sdboyer/hypercase/regfile.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use crate::archive;
use crate::decl::{Flaw, Output};
use crate::harness::NodeRun;
use crate::inputs::{Statement, stated};
use crate::internal::{diff, osfs, registry, tempwrite};
use crate::perturbations::trim_newline;
use crate::run::Runner;
use crate::suite::Ty;
use crate::toolchain::{LANG, MANIFEST};

impl Runner {
    /// What the package registered, as its registry records it. Go:
    /// ownRegistry.
    pub(crate) fn own_registry(&self) -> registry::Registry {
        let mut g = registry::Registry {
            corpus_root: self.root_at.clone(),
            test_files: self.test_files.clone(),
            target: self.target.clone(),
            update: self.own_update(),
            root_package: self.root_package,
            codes: self.hooks.codes.is_some(),
            positions: self.hooks.positions.is_some(),
            ..registry::Registry::default()
        };
        for l in &self.issue_links {
            g.issue_links.push(registry::IssueLink {
                pattern: l.pattern().to_owned(),
                url: l.url().to_owned(),
            });
        }
        for p in &self.flaws {
            g.flaws.push(registry::Flaw {
                name: p.name.as_str().to_owned(),
                description: p.description.clone(),
            });
        }
        for p in &self.properties {
            g.properties.push(registry::Property {
                name: p.name.as_str().to_owned(),
                description: p.description.clone(),
            });
        }
        for ct in &self.formats {
            let mut rt = registry::Format {
                dir: ct.dir.clone(),
                description: ct.description.clone(),
                r#type: type_name(ct.go_type),
                perturbations: Vec::new(),
            };
            for tr in &ct.perturbations {
                rt.perturbations.push(registry::Perturbation {
                    name: tr.name.clone(),
                    description: tr.description.clone(),
                    gives: flaw_names(&tr.gives),
                    keeps: flaw_names(&tr.keeps),
                    probe: tr.probe.is_some(),
                    owned: self.owns(tr),
                });
            }
            g.formats.push(rt);
        }
        for l in &self.morphisms {
            g.morphisms.push(registry::Morphism {
                name: l.name.clone(),
                description: l.description.clone(),
                input: type_name(l.input),
                product: type_name(l.output),
                owned: l.owned,
                file: l.file,
                corpora: self.corpora.get(&l.name).cloned().unwrap_or_default(),
                paths: self.paths.get(&l.name).cloned().unwrap_or_default(),
                outputs: registry_outputs(&l.outputs),
                product_files: registry_outputs(&l.product),
            });
        }
        for c in &self.tests {
            if c.morphism.is_some() {
                continue;
            }
            let mut consumes = type_name(c.consumes);
            if !c.corpus.is_empty() {
                consumes.spelling = registry::RAW_INPUT.to_owned();
            }
            g.suites.push(registry::Suite {
                name: c.name.clone(),
                description: c.description.clone(),
                consumes,
                corpora: self.corpora.get(&c.name).cloned().unwrap_or_default(),
                paths: self.paths.get(&c.name).cloned().unwrap_or_default(),
                probe: Some(c.probe.is_some()),
                outputs: registry_outputs(&c.outputs),
                classifier: c.classifier.as_ref().map(|cl| registry::Classifier {
                    name: cl.name.clone(),
                    description: cl.description.clone(),
                }),
            });
        }
        let checks: Vec<registry::Check> = self
            .checks
            .iter()
            .map(|c| registry::Check {
                name: c.name.as_str().to_owned(),
                description: c.description.clone(),
                hypothesis: c.hypothesis().map(|h| h.entry(self)),
                cross_check: c.cross_check().map(|cl| registry::CrossCheck {
                    tests: cl.tests.clone(),
                    files: cl.files.clone(),
                }),
            })
            .collect();
        // Go: a nil slice when the package registers none.
        g.checks = (!checks.is_empty()).then_some(checks);
        g
    }
}

/// A test's output declarations, as its registry records them. Go:
/// registryOutputs.
fn registry_outputs(os: &[Output]) -> Vec<registry::Output> {
    os.iter()
        .map(|o| registry::Output {
            pattern: o.pattern.clone(),
            description: o.description.clone(),
            inputs: recorded_inputs(stated(o.inputs.as_ref())).to_owned(),
        })
        .collect()
}

/// What a registry records of each statement an Inputs makes. Go:
/// recordedInputs, whose statesOther, which registration refuses, has no
/// counterpart.
fn recorded_inputs(s: Statement) -> &'static str {
    match s {
        Statement::None => registry::INPUTS_NONE,
        Statement::Func => registry::INPUTS_FUNC,
        Statement::All => registry::INPUTS_ALL,
        Statement::Positions => registry::INPUTS_POSITIONS,
    }
}

/// The names of flaws, in order. Go: flawNames.
pub(crate) fn flaw_names(ps: &[Flaw]) -> Vec<String> {
    ps.iter().map(|p| p.name.as_str().to_owned()).collect()
}

/// A Rust type as a registry records it: its spelling, as [`spelling`]
/// gives it, and its full path, [`std::any::type_name`]'s, which names each
/// type in it by its crate's path and its name, so two crates' types of
/// one name differ. Go: typeName.
pub(crate) fn type_name(t: Ty) -> registry::TypeName {
    registry::TypeName {
        spelling: spelling(t.name),
        path: t.name.to_owned(),
    }
}

/// A Rust type's spelling, from its full path, [`std::any::type_name`]'s: each
/// path in it shortened to its last module and its name, as `sheet::Parsed`,
/// and each type of the standard library's crates, `std`, `core` and `alloc`,
/// written by its name alone, as `Box<sheet::Parsed>`, `Vec<sheet::Row>` or
/// `String`. A name with no path, as `i64`, is written as it is, and so is all
/// that is no path: `&`, `<`, `, ` and the like. A name is ASCII letters,
/// digits and `_`, and every character that isn't ASCII, as all of type_name's
/// punctuation is ASCII. Go: reflect.Type's String, which spells a named type
/// by the name of its package and the type's name.
pub(crate) fn spelling(path: &str) -> String {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii();
    let mut out = String::new();
    let mut rest = path;
    while let Some(c) = rest.chars().next() {
        if !ident(c) {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        // A run of identifiers joined by ::.
        let mut n = 0;
        loop {
            n += rest[n..]
                .find(|c: char| !ident(c))
                .unwrap_or(rest.len() - n);
            match rest[n..].strip_prefix("::") {
                Some(more) if more.starts_with(ident) => n += 2,
                _ => break,
            }
        }
        let run = &rest[..n];
        match run.rsplit_once("::") {
            None => out += run,
            Some((modules, name)) => {
                let first = modules.split("::").next().unwrap_or(modules);
                if ["std", "core", "alloc"].contains(&first) {
                    out += name;
                } else {
                    let module = modules.rsplit("::").next().unwrap_or(modules);
                    out += &format!("{module}::{name}");
                }
            }
        }
        rest = &rest[n..];
    }
    out
}

impl Runner {
    /// Refuses the run, failing it, when the registry in the package's
    /// harness directory records a test target other than the run's: a
    /// crate has one test target that calls hypercase::main, since the
    /// update of each would write the harness directory over the other's,
    /// and delete as stale the files the other's update wrote. It refuses
    /// an update and a normal run alike, before either reads or writes
    /// anything there. A registry that can't be read or parsed, or that
    /// records no target, is left to [`Runner::check_registry`]. Go has no
    /// counterpart: a Go package has one test binary.
    pub(crate) fn refuse_target(&self, t: &mut NodeRun<'_>) -> bool {
        let p = jenny::fs::join(&[
            self.top.as_str(),
            &registry::path_of(LANG.rust, &self.pkg_at),
        ]);
        let Ok(data) = osfs::read_file(&p) else {
            return false;
        };
        let Ok(g) = registry::parse(&data) else {
            return false;
        };
        if g.target.is_empty() || g.target == self.target {
            return false;
        }
        t.error(format_args!(
            "{} was written by the run of the test target {}, and this run is of {}, a test target of the crate of {}. A crate has one test target that calls hypercase::main, so the run writes nothing.\nWhere {} is another target of the crate, call hypercase::main from one of the two alone. Where {} is {} renamed, give it its name {} again, or delete {}/ and run {} to write it again.",
            self.rel(&p),
            g.target,
            self.target,
            self.rel(&jenny::fs::join(&[self.pkg_dir.as_str(), MANIFEST.rust])),
            g.target,
            self.target,
            g.target,
            g.target,
            self.in_top(&self.harness),
            self.update_cmd()
        ));
        true
    }

    /// Compares the package's registry, at the top of its repository at
    /// `testdata/hypercase/rust/`, named by the package's path from there,
    /// with what it registered, like a golden, and an update writes it. In
    /// an update, a temp file of its own registry beside it, left by a write
    /// that was cut short, fails the run, and another package's temp file
    /// there is passed over, since it may be a write still running. A
    /// normal run's reading of the registries refuses every temp file
    /// there. A package's first update makes its harness directory with the
    /// registry in it, as [`tempwrite::unsynced_with_dir`] writes it, so
    /// another package's update, which reads the registries as it runs,
    /// never finds the harness directory without its registry, which every
    /// reader refuses. In an update, the temp directory of its own harness
    /// directory, beside it, left by a first update that was cut short,
    /// fails the run as its registry's temp file does. Go: checkRegistry.
    pub(crate) fn check_registry(&self, t: &mut NodeRun<'_>) {
        let p = jenny::fs::join(&[
            self.top.as_str(),
            &registry::path_of(LANG.rust, &self.pkg_at),
        ]);
        let dir = jenny::fs::dir(&p);
        if self.update {
            let entries = match osfs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) => {
                    if !err.is_not_exist() {
                        t.error(format_args!("reading {}: {}", self.rel(&dir), err));
                    }
                    Vec::new()
                }
            };
            for e in &entries {
                if archive::is_temp_of(e.name(), &jenny::fs::base(&p)) {
                    t.error(format_args!(
                        "{} is a temp file left by a write that was cut short.\nDelete it.",
                        self.rel(&jenny::fs::join(&[dir.as_str(), e.name()]))
                    ));
                }
            }
            let lang_dir = jenny::fs::dir(&dir);
            let entries = match osfs::read_dir(&lang_dir) {
                Ok(entries) => entries,
                Err(err) => {
                    if !err.is_not_exist() {
                        t.error(format_args!("reading {}: {}", self.rel(&lang_dir), err));
                    }
                    Vec::new()
                }
            };
            for e in &entries {
                if archive::is_temp_of(e.name(), &jenny::fs::base(&dir)) {
                    t.error(format_args!(
                        "{} is a temp file left by a write that was cut short.\nDelete it.",
                        self.rel(&jenny::fs::join(&[lang_dir.as_str(), e.name()]))
                    ));
                }
            }
        }
        let want = self.own_registry().marshal();
        let got = match osfs::read_file(&p) {
            Ok(got) => Some(got),
            Err(err) if err.is_not_exist() => None,
            Err(err) => {
                t.error(format_args!("reading {}: {}", self.rel(&p), err));
                return;
            }
        };
        if self.update {
            if got.as_ref() == Some(&want) {
                return;
            }
            if let Err(err) = tempwrite::unsynced_with_dir(&p, &want) {
                t.error(format_args!("writing {}: {}", self.rel(&p), err));
            }
            return;
        }
        match got {
            None => t.error(format_args!(
                "{} is missing. It records what the package registers, for tools and for the root-package check.\nRun {} to write it.",
                self.rel(&p),
                self.update_cmd()
            )),
            Some(got) if got != want => t.error(format_args!(
                "{} differs from what the package registers (-committed +registered):\n{}\nRun {} to write it, and read the diff before committing.",
                self.rel(&p),
                trim_newline(&diff::lines(&got, &want)),
                self.update_cmd()
            )),
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod regfile_test;
