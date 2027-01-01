// Ported from github.com/sdboyer/hypercase/archive/outcome.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;

use jenny::quote::quote_bytes;

use super::{Name, valid_name};
use crate::internal::utf8;

/// The name of a hypercase's outcome, in its test's directory:
/// `out/<test>/<lang>/outcome`, and the same under a variant's prefix.
pub const OUTCOME_FILE: &str = "outcome";

/// The name of a known gap's failure messages, beside its outcome: what
/// its test reported, each message ending in a newline. Like the outcome,
/// it is part of the verdict, and the inputs file doesn't map it.
pub const FAILURE_FILE: &str = "failure";

/// The states of an outcome, the first word of its first line.
pub const PASSED: &str = "passed";
pub const FAILED: &str = "failed";
pub const PANICKED: &str = "panicked";
pub const STOPPED: &str = "stopped";
pub const SKIPPED: &str = "skipped";

/// The states an outcome may have, in the order a reader meets them.
pub const STATES: [&str; 5] = [PASSED, FAILED, PANICKED, STOPPED, SKIPPED];

/// The keys of an outcome's lines after its first, in the order they come.
const CODES_KEY: &str = "codes";
const READS_KEY: &str = "reads";

/// A hypercase's outcome, as its outcome file holds it: the test's verdict on
/// the hypercase, with the codes of the error the hypercase wrote and the flaws its
/// input states that its test read. Each state carries exactly the parts
/// its format gives it, so every Outcome is one an outcome file holds. Go:
/// Outcome, a struct of State, Detail, Codes and Reads, whose Check reports
/// what makes one no file holds. A code and a detail are bytes, as Go's
/// strings are, so one that isn't UTF-8 reads and writes as Go's does.
///
/// A state's parts are its fields, so a part its format doesn't give it
/// can't be written, as a skipped outcome's codes, which Go's Check refuses
/// with "only a passed or a failed outcome has codes":
///
/// ```compile_fail
/// use std::collections::BTreeSet;
/// use hypercase::archive::{Code, Detail, Outcome};
///
/// let codes: BTreeSet<Code> = [Code::parse("S1").unwrap()].into();
/// let _ = Outcome::Skipped { reason: Detail::parse("no").unwrap(), codes };
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The test passed, with a classifier's detail or none, the codes of
    /// the error it wrote, sorted byte by byte and each once, and the
    /// flaws its input states that it read.
    Passed {
        detail: Option<Detail>,
        codes: BTreeSet<Code>,
        reads: BTreeSet<Name>,
    },
    /// The test failed, with the same parts as a passed one.
    Failed {
        detail: Option<Detail>,
        codes: BTreeSet<Code>,
        reads: BTreeSet<Name>,
    },
    /// The test panicked, after it read these of the flaws its input
    /// states.
    Panicked { reads: BTreeSet<Name> },
    /// The input stopped, at the named morphism.
    Stopped { morphism: Name },
    /// The probe said the input is not for the test, for this reason.
    Skipped { reason: Detail },
}

impl Outcome {
    /// The outcome's state, one of [`STATES`].
    pub fn state(&self) -> &'static str {
        match self {
            Outcome::Passed { .. } => PASSED,
            Outcome::Failed { .. } => FAILED,
            Outcome::Panicked { .. } => PANICKED,
            Outcome::Stopped { .. } => STOPPED,
            Outcome::Skipped { .. } => SKIPPED,
        }
    }

    /// The outcome's detail: a classifier's, the morphism where the input
    /// stopped, or the probe's reason. A panicked outcome has none.
    pub fn detail(&self) -> Option<&[u8]> {
        match self {
            Outcome::Passed { detail, .. } | Outcome::Failed { detail, .. } => {
                detail.as_ref().map(Detail::as_bytes)
            }
            Outcome::Panicked { .. } => None,
            Outcome::Stopped { morphism } => Some(morphism.as_str().as_bytes()),
            Outcome::Skipped { reason } => Some(reason.as_bytes()),
        }
    }

    /// The codes of the error a passed or a failed hypercase wrote.
    pub fn codes(&self) -> Option<&BTreeSet<Code>> {
        match self {
            Outcome::Passed { codes, .. } | Outcome::Failed { codes, .. } => Some(codes),
            _ => None,
        }
    }

    /// The flaws the hypercase's input states that its test read: none for a
    /// stopped or a skipped hypercase, which ran nothing. A flaw the input
    /// doesn't state is none of them, whether or not the test read it.
    pub fn reads(&self) -> Option<&BTreeSet<Name>> {
        match self {
            Outcome::Passed { reads, .. }
            | Outcome::Failed { reads, .. }
            | Outcome::Panicked { reads } => Some(reads),
            _ => None,
        }
    }

    /// The outcome file's bytes: the state, then the detail after a space,
    /// if any, on the first line; then a line of the codes, if any; then a
    /// line of the reads, if any. Each line ends with a newline.
    ///
    /// ```text
    /// passed
    /// passed <detail>
    /// failed
    /// failed <detail>
    /// panicked
    /// stopped <morphism>
    /// skipped <reason>
    /// codes <code> <code>
    /// reads <flaw> <flaw>
    /// ```
    pub fn format(&self) -> Vec<u8> {
        let mut b = self.state().as_bytes().to_vec();
        if let Some(d) = self.detail() {
            b.push(b' ');
            b.extend_from_slice(d);
        }
        b.push(b'\n');
        if let Some(codes) = self.codes().filter(|c| !c.is_empty()) {
            b.extend_from_slice(CODES_KEY.as_bytes());
            for c in codes {
                b.push(b' ');
                b.extend_from_slice(c.as_bytes());
            }
            b.push(b'\n');
        }
        if let Some(reads) = self.reads().filter(|r| !r.is_empty()) {
            b.extend_from_slice(READS_KEY.as_bytes());
            for r in reads {
                b.push(b' ');
                b.extend_from_slice(r.as_str().as_bytes());
            }
            b.push(b'\n');
        }
        b
    }

    /// The outcome on one line, as a message or a report gives it: its
    /// lines joined by a semicolon and a space. Go: Line.
    pub fn line(&self) -> Vec<u8> {
        let f = self.format();
        let text = f.strip_suffix(b"\n").unwrap_or(&f);
        let mut b = Vec::with_capacity(text.len());
        for (i, line) in text.split(|&c| c == b'\n').enumerate() {
            if i > 0 {
                b.extend_from_slice(b"; ");
            }
            b.extend_from_slice(line);
        }
        b
    }
}

/// One code of an outcome: not empty, and holding no space, semicolon,
/// carriage return or newline. Its bytes need not be UTF-8, as a Go
/// string's needn't. The codes of an outcome sort byte by byte, as Go's
/// do.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Code(Vec<u8>);

impl Code {
    /// The code, or what makes the bytes no code an outcome holds, in Go's
    /// words. Go: CheckCode.
    pub fn parse(code: impl AsRef<[u8]>) -> Result<Code, jenny::Error> {
        let code = code.as_ref();
        check_code(code)?;
        Ok(Code(code.to_vec()))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Go: CheckCode.
fn check_code(code: &[u8]) -> Result<(), jenny::Error> {
    if code.is_empty() || code.iter().any(|c| b" ;\r\n".contains(c)) {
        return Err(jenny::Error::new(format!(
            "the code {} can't be held in an outcome: a code is not empty, and holds no space, semicolon, carriage return or newline",
            quote_bytes(code)
        )));
    }
    Ok(())
}

/// What follows an outcome's state: a probe's reason or a classifier's
/// detail, one line, not empty, with no space at either end and no
/// semicolon, so that the outcome's [`Outcome::line`] is one no other
/// outcome has. Its bytes need not be UTF-8, as a Go string's needn't.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Detail(Vec<u8>);

impl Detail {
    /// The detail, or what makes the bytes no detail an outcome holds, in
    /// Go's words. Go: CheckDetail.
    pub fn parse(text: impl AsRef<[u8]>) -> Result<Detail, jenny::Error> {
        let text = text.as_ref();
        check_detail(text)?;
        Ok(Detail(text.to_vec()))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Go: CheckDetail, whose white space is Unicode's.
pub(super) fn check_detail(text: &[u8]) -> Result<(), jenny::Error> {
    if !one_line(text) {
        return Err(jenny::Error::new(format!(
            "{} can't be held in an outcome: it is one line, not empty, with no space at either end",
            quote_bytes(text)
        )));
    }
    if text.contains(&b';') {
        return Err(jenny::Error::new(format!(
            "{} can't be an outcome's detail: it has a semicolon, which joins an outcome's lines when it is shown on one",
            quote_bytes(text)
        )));
    }
    Ok(())
}

/// Whether text is one line, not empty, with no space at either end. Go:
/// oneLine.
pub(super) fn one_line(text: &[u8]) -> bool {
    !text.is_empty() && !text.iter().any(|c| b"\n\r".contains(c)) && !space_at_either_end(text)
}

/// Whether the bytes start or end with white space, as Unicode defines it.
/// Go: `strings.TrimSpace(text) != text`, which trims from each end the
/// runes that are white space, and stops at the first that isn't: a byte
/// that starts no valid UTF-8 sequence decodes as U+FFFD, which isn't.
fn space_at_either_end(text: &[u8]) -> bool {
    utf8::first_char(text).0.is_whitespace() || utf8::last_char(text).0.is_whitespace()
}

/// An outcome as Go's struct holds it, before its Check: its parts as the
/// file's bytes, which needn't be UTF-8. Go: Outcome.
struct Parts<'a> {
    state: &'a [u8],
    detail: &'a [u8],
    codes: Option<Vec<&'a [u8]>>,
    reads: Option<Vec<&'a [u8]>>,
}

impl Parts<'_> {
    /// What makes the outcome one no outcome file holds. Each code holds no
    /// space, semicolon, carriage return or newline, and the codes are
    /// sorted, each once; each read is a flaw's name, and the reads are
    /// sorted, each once; the detail is one line with no space at either
    /// end and no semicolon; and each state has the parts its format gives
    /// it. Go: Outcome.Check.
    fn check(&self) -> Result<(), jenny::Error> {
        let Some(state) = STATES.iter().find(|s| s.as_bytes() == self.state) else {
            return Err(jenny::Error::new(format!(
                "an outcome starts with its state, one of {}, not {}",
                STATES.join(", "),
                quote_bytes(self.state)
            )));
        };
        let codes = self.codes.as_deref().unwrap_or_default();
        let reads = self.reads.as_deref().unwrap_or_default();
        let ran = *state == PASSED || *state == FAILED;
        if !codes.is_empty() && !ran {
            return Err(jenny::Error::new(format!(
                "only a passed or a failed outcome has codes, and this one is {state}"
            )));
        }
        if !reads.is_empty() && !ran && *state != PANICKED {
            return Err(jenny::Error::new(format!(
                "only a passed, a failed or a panicked outcome has reads, and this one is {state}"
            )));
        }
        for (i, c) in codes.iter().enumerate() {
            check_code(c)?;
            if i > 0 && codes[i - 1] >= *c {
                // Go writes the codes' bytes as they are; a message is
                // text, so bytes that aren't UTF-8 read as U+FFFD.
                return Err(jenny::Error::new(format!(
                    "an outcome's codes are sorted byte by byte, each once, and {} follows {}",
                    String::from_utf8_lossy(c),
                    String::from_utf8_lossy(codes[i - 1])
                )));
            }
        }
        for (i, r) in reads.iter().enumerate() {
            if !std::str::from_utf8(r).is_ok_and(valid_name) {
                return Err(jenny::Error::new(format!(
                    "an outcome's reads are flaws' names, and {} is no flaw's name",
                    quote_bytes(r)
                )));
            }
            if i > 0 && reads[i - 1] >= *r {
                return Err(jenny::Error::new(format!(
                    "an outcome's reads are sorted byte by byte, each once, and {} follows {}",
                    String::from_utf8_lossy(r),
                    String::from_utf8_lossy(reads[i - 1])
                )));
            }
        }
        if !self.detail.is_empty() {
            check_detail(self.detail)?;
        }
        let morphism = std::str::from_utf8(self.detail).ok();
        match *state {
            PANICKED if !self.detail.is_empty() => Err(jenny::Error::new("panicked has no detail")),
            STOPPED if self.detail.is_empty() => Err(jenny::Error::new(
                "stopped is followed by the morphism where the input stopped",
            )),
            STOPPED if !morphism.is_some_and(valid_name) => Err(jenny::Error::new(format!(
                "stopped is followed by the morphism where the input stopped, and {} is no morphism's name",
                quote_bytes(self.detail)
            ))),
            SKIPPED if self.detail.is_empty() => Err(jenny::Error::new(
                "skipped is followed by the probe's reason",
            )),
            _ => Ok(()),
        }
    }

    /// The outcome, once [`Parts::check`] passes it.
    fn outcome(&self) -> Outcome {
        let detail = (!self.detail.is_empty()).then(|| Detail(self.detail.to_vec()));
        let codes = || {
            self.codes
                .iter()
                .flatten()
                .map(|c| Code(c.to_vec()))
                .collect()
        };
        let reads = || {
            self.reads
                .iter()
                .flatten()
                .map(|r| {
                    std::str::from_utf8(r)
                        .ok()
                        .and_then(Name::parse)
                        .expect("a checked flaw's name")
                })
                .collect()
        };
        match self.state {
            b"passed" => Outcome::Passed {
                detail,
                codes: codes(),
                reads: reads(),
            },
            b"failed" => Outcome::Failed {
                detail,
                codes: codes(),
                reads: reads(),
            },
            b"panicked" => Outcome::Panicked { reads: reads() },
            b"stopped" => Outcome::Stopped {
                morphism: std::str::from_utf8(self.detail)
                    .ok()
                    .and_then(Name::parse)
                    .expect("a checked morphism's name"),
            },
            _ => Outcome::Skipped {
                reason: Detail(self.detail.to_vec()),
            },
        }
    }
}

/// Reads an outcome file. It accepts only the bytes [`Outcome::format`]
/// writes, so an outcome reads one way.
pub fn parse_outcome(data: &[u8]) -> Result<Outcome, jenny::Error> {
    let text = match data.strip_suffix(b"\n") {
        Some(text) if !text.contains(&b'\r') => text,
        _ => {
            return Err(jenny::Error::new(
                "an outcome is lines, each ending with a newline, with no carriage return",
            ));
        }
    };
    let mut lines = text.split(|&c| c == b'\n');
    let (state, detail) = cut(lines.next().unwrap_or_default(), b" ");
    let mut o = Parts {
        state,
        detail,
        codes: None,
        reads: None,
    };
    for line in lines {
        let (key, list) = cut(line, b" ");
        let list = Some(list.split(|&c| c == b' ').collect());
        if key == CODES_KEY.as_bytes() && o.codes.is_none() && o.reads.is_none() {
            o.codes = list;
        } else if key == READS_KEY.as_bytes() && o.reads.is_none() {
            o.reads = list;
        } else {
            return Err(jenny::Error::new(format!(
                "the outcome line {} is not one an outcome file holds: the state's line is followed by a line of codes, then a line of reads, each at most once",
                quote_bytes(line)
            )));
        }
    }
    o.check()?;
    let outcome = o.outcome();
    let formatted = outcome.format();
    if formatted != data {
        return Err(jenny::Error::new(format!(
            "the outcome {} is not one an outcome file holds: it reads as {}",
            quote_bytes(text),
            quote_bytes(formatted.strip_suffix(b"\n").unwrap_or(&formatted))
        )));
    }
    Ok(outcome)
}

/// Go: strings.Cut, of bytes, with the found flag dropped.
fn cut<'a>(s: &'a [u8], sep: &[u8]) -> (&'a [u8], &'a [u8]) {
    match s.windows(sep.len()).position(|w| w == sep) {
        Some(i) => (&s[..i], &s[i + sep.len()..]),
        None => (s, &[]),
    }
}

#[cfg(test)]
mod outcome_test;
