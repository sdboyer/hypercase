// Ported from github.com/sdboyer/hypercase/internal/crosscheck/crosscheck.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use crate::archive::valid_name;

/// The word of a pattern that stands for one or more words of a test's
/// name. Go: Star.
pub const STAR: &str = "*";

/// Whether `s` is a pattern: a test's name in which one word is
/// [`STAR`], as in `*-iterative`. A test's name has no `*`, so a pattern
/// names no test. Go: IsPattern.
pub fn is_pattern(s: &str) -> bool {
    let Some((pre, post)) = s.split_once(STAR) else {
        return false;
    };
    (pre.is_empty() || pre.ends_with('-'))
        && (post.is_empty() || post.starts_with('-'))
        && valid_name(&format!("{pre}x{post}"))
}

/// The words that a pattern's `*` stands for in a test's name, where the
/// pattern matches the name. Each word of the pattern but its `*` is that
/// word of the name, in order, and the `*` is one word of the name or
/// more. Go: match, which gives the words and whether it matches.
pub(crate) fn r#match<'a>(pattern: &str, name: &'a str) -> Option<&'a str> {
    let (pre, post) = pattern.split_once(STAR).unwrap_or((pattern, ""));
    if name.len() <= pre.len() + post.len() || !name.starts_with(pre) || !name.ends_with(post) {
        return None;
    }
    let words = &name[pre.len()..name.len() - post.len()];
    (!words.starts_with('-') && !words.ends_with('-')).then_some(words)
}

/// The groups of tests a cross-check pairs, from its tests as it gives
/// them, each a test's name or a pattern, and the tests there are. The
/// hypercases of each group's tests of an input commit the same files.
///
/// Where the tests given are names, they are one group, in the order
/// given. Where they are patterns, the first picks the tests: each test of
/// `tests` its pattern matches makes a group, with the test each other
/// pattern names when its `*` stands for the same words, in the order
/// given. So `*-iterative` and `*` pair evaluate-iterative with evaluate. A
/// test the other patterns name is in its group whether or not `tests` has
/// it. A group in which two patterns name the same test is left out, since
/// it would compare a test with itself: `a-*` and `*-a` name a-a twice. The
/// groups are in the order of `tests`. Go: Pairs.
pub fn pairs(given: &[String], tests: &[String]) -> Vec<Vec<String>> {
    if !is_pattern(&given[0]) {
        return vec![given.to_vec()];
    }
    let mut out = Vec::new();
    for t in tests {
        let Some(words) = r#match(&given[0], t) else {
            continue;
        };
        let mut g = vec![t.clone()];
        for p in &given[1..] {
            g.push(p.replacen(STAR, words, 1));
        }
        if g.iter().collect::<BTreeSet<_>>().len() < g.len() {
            continue;
        }
        out.push(g);
    }
    out
}

/// A cross-check's standing for one input. Go: the constants Agrees,
/// Differs, Unpaired and Exempt, strings, which [`Standing::as_str`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Every test of the cross-check has a hypercase of the input, and the hypercases
    /// commit the same files.
    Agrees,
    /// Every test of the cross-check has a hypercase of the input, and some file
    /// is not the same in all of them.
    Differs,
    /// Some tests of the cross-check have a hypercase of the input and others
    /// have none.
    Unpaired,
    /// Gaps leave fewer than two hypercases to compare: a gap marks the hypercase of
    /// one of the tests, or the perturbation's variant the hypercase is on, which
    /// says that language's files are wrong, so the cross-check leaves the
    /// hypercase out, and fewer than two hypercases written remain that no gap marks.
    /// Only the cross-check hypercase has built in, of a test's languages,
    /// has it.
    Exempt,
}

impl Standing {
    /// The standing as Go's constant's string gives it: agrees, differs,
    /// unpaired or exempt.
    pub fn as_str(self) -> &'static str {
        match self {
            Standing::Agrees => "agrees",
            Standing::Differs => "differs",
            Standing::Unpaired => "unpaired",
            Standing::Exempt => "exempt",
        }
    }
}

/// A cross-check's standing for one input, and its detail.
///
/// `tests` are the cross-check's tests, in the cross-check's order. `files`
/// has, for each test that has a hypercase of the input, the files that hypercase
/// commits, by path under `out/<test>/<lang>/`. At least one test has a hypercase.
/// `only` lists the files the cross-check compares; when it is empty, the
/// cross-check compares every file.
///
/// For [`Standing::Differs`], the detail lists the files that are not the
/// same in every hypercase, sorted. A file that one hypercase has and another lacks
/// counts as different. For [`Standing::Unpaired`], it lists the tests
/// that have no hypercase, in the cross-check's order. For
/// [`Standing::Agrees`], it is empty. Go: Compare, whose detail for Agrees
/// is nil.
pub fn compare(
    tests: &[String],
    files: &BTreeMap<&str, &BTreeMap<String, Vec<u8>>>,
    only: &[String],
) -> (Standing, Vec<String>) {
    let unpaired: Vec<String> = tests
        .iter()
        .filter(|t| !files.contains_key(t.as_str()))
        .cloned()
        .collect();
    if !unpaired.is_empty() {
        return (Standing::Unpaired, unpaired);
    }
    let mut names: BTreeSet<&str> = only.iter().map(String::as_str).collect();
    if only.is_empty() {
        for t in tests {
            names.extend(files[t.as_str()].keys().map(String::as_str));
        }
    }
    let first = files[tests[0].as_str()];
    let differ: Vec<String> = names
        .into_iter()
        .filter(|name| {
            tests[1..]
                .iter()
                .any(|t| files[t.as_str()].get(*name) != first.get(*name))
        })
        .map(str::to_owned)
        .collect();
    if differ.is_empty() {
        (Standing::Agrees, differ)
    } else {
        (Standing::Differs, differ)
    }
}

#[cfg(test)]
mod crosscheck_test;
