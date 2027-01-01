// Ported from github.com/sdboyer/hypercase/internal/report/text.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::io::{BufWriter, Write};

use super::html::problem_groups;
use super::{Change, Rank, Report};

#[cfg(test)]
mod text_test;

impl Report {
    /// Writes the problems, the changed findings, the changed gaps of variants
    /// and the ranked changes as plain text. Where the report read nothing at A
    /// ([`Report::unread`]), the first lines say so. The problems, when there
    /// are any, come next, under the heading `problems`: under it, a line per
    /// revision that has them, in the report's order, and under that, one line
    /// per problem, its place, where it has one, then what it is. The changed
    /// findings, when there are any, come next, under the heading `findings
    /// changed`: under it, a line per check whose findings changed, its
    /// package's directory, then its name, and under that, each finding only at
    /// A, marked `-`, then each only at B, marked `+`, each as a diff shows a
    /// line. The perturbations' variants whose own gap changed, when there are
    /// any, come next, under the heading `variants' gaps changed`: under it, a
    /// line per variant, its input, how its gap changed, labelled a known, a
    /// closed or an unrecorded gap, and the gap's text, at B, or at A for a gap
    /// removed. Each rank that has changes has a heading, in rank order. Under
    /// it is one line per hypercase: its input, its test, and its outcome, or the
    /// change in it, so the outcome file is never listed as a file, and nor is
    /// the inputs file. Under each hypercase is one line per other file of the hypercase
    /// that was added, changed or removed, or whose reverse map alone changed,
    /// and under a file that both revisions map, what changed in its map: each
    /// line of A's that B's lacks, marked `-`, then each of B's that A's lacks,
    /// marked `+`.
    ///
    /// Go writes through a bufio.Writer, and returns the first error its
    /// writer gives, as this does; its lines' bytes are written as they
    /// are.
    pub fn write_text(&self, w: &mut dyn Write) -> std::io::Result<()> {
        // Go's bufio.Writer, of its default size, whose Flush writes what
        // it holds and doesn't flush the writer under it.
        let mut bw = BufWriter::with_capacity(4096, w);
        if !self.unread.is_empty() {
            bw.write_all(format!("{}\n", self.unread).as_bytes())?;
        }
        if !self.problems.is_empty() {
            bw.write_all(b"problems\n")?;
        }
        for g in problem_groups(&self.problems) {
            bw.write_all(format!("  at {}\n", g.at).as_bytes())?;
            for p in g.problems {
                let mut line = p.msg.clone();
                if !p.r#where.is_empty() {
                    line = format!("{}: {line}", p.r#where);
                }
                bw.write_all(format!("    {line}\n").as_bytes())?;
            }
        }
        if !self.findings.is_empty() {
            bw.write_all(b"findings changed\n")?;
        }
        for fc in &self.findings {
            bw.write_all(format!("  {} {}\n", fc.package, fc.check).as_bytes())?;
            for f in &fc.disappeared {
                bw.write_all(format!("    - {f}\n").as_bytes())?;
            }
            for f in &fc.appeared {
                bw.write_all(format!("    + {f}\n").as_bytes())?;
            }
        }
        if !self.variant_gaps.is_empty() {
            bw.write_all(b"variants' gaps changed\n")?;
        }
        for ch in &self.variant_gaps {
            let mut line = format!("  {}: {}: ", ch.input, ch.words()).into_bytes();
            line.extend(ch.gap().text.0.iter().flat_map(|s| s.text.iter().copied()));
            line.push(b'\n');
            bw.write_all(&line)?;
        }
        for (i, ch) in self.changes.iter().enumerate() {
            if i == 0 || self.changes[i - 1].rank != ch.rank {
                bw.write_all(format!("{}\n", ch.rank).as_bytes())?;
            }
            let mut line = format!("  {} {}: ", ch.input, ch.test).into_bytes();
            line.extend_from_slice(&ch.outcomes().join(&b" -> "[..]));
            line.push(b'\n');
            bw.write_all(&line)?;
            for f in &ch.files {
                bw.write_all(format!("    {} {}\n", f.path, f.how).as_bytes())?;
                for l in &f.ranges {
                    bw.write_all(format!("      {} {}\n", char::from(l.kind), l.text).as_bytes())?;
                }
            }
        }
        bw.into_inner().map_err(|err| err.into_error())?;
        Ok(())
    }
}

impl Change {
    /// The outcomes the change shows: at A and at B when the outcome
    /// changed; at A when the hypercase disappeared; and at B otherwise. Each is
    /// bytes, as the outcome file has it.
    pub fn outcomes(&self) -> Vec<&[u8]> {
        match self.rank {
            Rank::OutcomeChanged => vec![&self.before, &self.after],
            Rank::Disappeared => vec![&self.before],
            _ => vec![&self.after],
        }
    }
}
