// Ported from github.com/sdboyer/hypercase/internal/report/links.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use crate::internal::pattern::{self, Pattern, SyntaxError};
use crate::internal::registry::IssueLink;

#[cfg(test)]
mod links_test;

/// Text that may link to issues: a run of segments, each plain or linked.
/// Go: `type Text []Segment`. Go's nil Text is the empty one here: a linker
/// gives nil for no text and never an empty Text that isn't nil, and the
/// page tests a Text by its length, so the two need not be told apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text(pub Vec<Segment>);

impl Text {
    /// Whether the text has no segment. Go: `len(t) == 0`, which the page's
    /// `if` and `with` test.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A piece of text, and the URL it links to, or empty. Both are bytes, as
/// Go's strings are: the text may be an archive's, which needn't be UTF-8,
/// and the URL may hold pieces of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Segment {
    pub text: Vec<u8>,
    pub url: Vec<u8>,
}

/// Links the text that names an issue to the issue, through a project's
/// link patterns. Go: linker.
pub(super) struct Linker {
    links: Vec<Link>,
}

/// Go: link.
struct Link {
    re: Pattern,
    url: String,
}

/// A link pattern that isn't a regular expression. Go: badLink.
#[derive(Debug)]
pub(super) struct BadLink {
    pub(super) pattern: String,
    pub(super) err: SyntaxError,
}

/// Compiles link patterns, each once, sorted by pattern and then URL, which
/// is the order that breaks a tie between two matches of one length at one
/// place. It leaves out each pattern that isn't a regular expression, and
/// returns it, with its error. Go: newLinker.
pub(super) fn new_linker(links: &[IssueLink]) -> (Linker, Vec<BadLink>) {
    let mut links = links.to_vec();
    // Equal links are the same link, so an unstable sort gives Go's order.
    links.sort_unstable_by(|a, b| a.pattern.cmp(&b.pattern).then_with(|| a.url.cmp(&b.url)));
    links.dedup();
    let mut l = Linker { links: Vec::new() };
    let mut bad: Vec<BadLink> = Vec::new();
    for il in links {
        match pattern::compile(&il.pattern) {
            Ok(re) => l.links.push(Link { re, url: il.url }),
            Err(err) => {
                if bad.last().is_none_or(|b| b.pattern != il.pattern) {
                    bad.push(BadLink {
                        pattern: il.pattern,
                        err,
                    });
                }
            }
        }
    }
    (l, bad)
}

impl Linker {
    /// Links each match in `s` to the URL its pattern's template makes from
    /// it. Where matches overlap, the one that starts first wins, then the
    /// longer, then the one whose pattern sorts first. A match of no text
    /// links nothing. Go: linker.text, whose string is bytes here: a byte
    /// that isn't UTF-8 is matched by no class, `.` or `\x{FFFD}` of a
    /// pattern, where Go's regexp matches it in a string as U+FFFD.
    pub(super) fn text(&self, s: &[u8]) -> Text {
        if s.is_empty() {
            return Text::default();
        }
        struct Match {
            start: usize,
            end: usize,
            link: usize,
            idx: Vec<Option<(usize, usize)>>,
        }
        let mut ms = Vec::new();
        for (i, lk) in self.links.iter().enumerate() {
            for idx in lk.re.matches(s) {
                let Some((start, end)) = idx[0] else {
                    unreachable!("a match has bounds");
                };
                if start < end {
                    ms.push(Match {
                        start,
                        end,
                        link: i,
                        idx,
                    });
                }
            }
        }
        // One pattern's matches start at different places, so no two
        // matches compare equal, and an unstable sort gives Go's order.
        ms.sort_unstable_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then_with(|| b.end.cmp(&a.end))
                .then_with(|| a.link.cmp(&b.link))
        });
        let mut out = Vec::new();
        let mut pos = 0;
        for m in &ms {
            if m.start < pos {
                continue;
            }
            if m.start > pos {
                out.push(Segment {
                    text: s[pos..m.start].to_vec(),
                    url: Vec::new(),
                });
            }
            let lk = &self.links[m.link];
            let mut url = Vec::new();
            lk.re.expand(&mut url, &lk.url, s, &m.idx);
            out.push(Segment {
                text: s[m.start..m.end].to_vec(),
                url,
            });
            pos = m.end;
        }
        if pos < s.len() {
            out.push(Segment {
                text: s[pos..].to_vec(),
                url: Vec::new(),
            });
        }
        Text(out)
    }
}
