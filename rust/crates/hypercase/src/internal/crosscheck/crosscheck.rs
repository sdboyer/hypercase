// Ported from github.com/sdboyer/hypercase/internal/crosscheck/crosscheck.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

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
// Pairs's, once it is ported.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn r#match<'a>(pattern: &str, name: &'a str) -> Option<&'a str> {
    let (pre, post) = pattern.split_once(STAR).unwrap_or((pattern, ""));
    if name.len() <= pre.len() + post.len() || !name.starts_with(pre) || !name.ends_with(post) {
        return None;
    }
    let words = &name[pre.len()..name.len() - post.len()];
    (!words.starts_with('-') && !words.ends_with('-')).then_some(words)
}

#[cfg(test)]
mod crosscheck_test;
