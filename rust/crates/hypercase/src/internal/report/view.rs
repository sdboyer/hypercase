// Ported from github.com/sdboyer/hypercase/internal/report/view.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's view.go builds the model of hypercase view, which the port doesn't
// have yet. The report shares one part of it, misplacedGaps.

use super::Problem;
use super::load::Snapshot;
use crate::archive::SKIPPED;

#[cfg(test)]
mod view_test;

/// A problem for each case that a gaps line marks and that ran nothing,
/// which the run refuses ([`Verdict::misplaced`](super::load::Verdict)):
/// one the probe skipped, or where lifting stopped. They come by where the
/// line is, then by the case's address, since a `variant/*` line marks the
/// cases of several variants. The report lists them with the snapshot's
/// problems, as Go's view does too. Go: misplacedGaps.
pub(super) fn misplaced_gaps(s: &Snapshot) -> Vec<Problem> {
    let mut out = Vec::new();
    for (ck, r#where) in &s.gap_at {
        if !s.judge(ck).misplaced {
            continue;
        }
        let c = &s.cases[ck];
        // A case that ran nothing says stopped or skipped, and each has a
        // detail: the lift, or the probe's reason.
        let detail = String::from_utf8_lossy(
            c.outcome
                .as_ref()
                .and_then(|o| o.detail())
                .unwrap_or_default(),
        )
        .into_owned();
        let why = if c.state() == SKIPPED {
            format!("{}'s probe skipped it: {detail}", ck.test)
        } else {
            format!("lifting stopped at {detail}")
        };
        out.push(Problem {
            at: s.rev.name.clone(),
            r#where: r#where.clone(),
            msg: format!(
                "the line marks {} under {}, and {why}, so the case ran nothing. A gaps line marks a case whose test fails, so the run refuses this one.",
                ck.c, ck.test
            ),
            case: format!("{}#{}", ck.c, ck.test),
            ..Problem::default()
        });
    }
    // Go: slices.SortFunc, by where, then case. No two problems are of one
    // case, so no two tie.
    out.sort_by(|a, b| a.r#where.cmp(&b.r#where).then_with(|| a.case.cmp(&b.case)));
    out
}
