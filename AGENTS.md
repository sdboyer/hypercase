# Working in hypercase

hypercase is a Go test framework. Its tutorial, `TUTORIAL.md`, shows how it
works. Every change follows the rules below.

## Rules

1. **No claim without a test.** This covers a mechanism ("X fails because
   Y"), a comparison ("better than main"), a regression ("fails on main")
   and a fix ("this fixes Z"). It applies to issues, PR descriptions, commit
   messages and review replies alike. Show the test failing without the
   change and passing with it. A claim that no test can show yet is
   labelled untested, or left out.
2. **Never a flaky test.** New tests pass `go test -count=20` before they
   are committed. Nothing a test compares depends on map iteration order, the
   clock, the environment or test order. A flake that turns up is fixed at
   its cause, never retried or skipped.
3. **Descriptions everywhere.** Everything a project registers with hypercase
   carries a description, and the framework enforces it. That covers flaws,
   corpus types, morphisms, suites, every output declaration (`stdout.txt`,
   `stderr.txt` and `error.txt` included), perturbations, classifiers, corpus
   checks, properties, hypotheses and their predicates. It also covers each
   archive's comment, which describes its base input, each hand-written
   variant's `variant/<name>/about`, and the text of each gap in `gaps`, which
   says what is right and names the issue it waits on. A missing description
   fails the run, but does not stop an update from writing outputs.
   hypercase's own corpus follows the rule too.
4. **No internals.** The repo is public. Issues, PRs, code, comments,
   examples and test data carry nothing from a private system: no internal
   hostnames, service names, error codes, ticket keys, account ids or
   people. Examples use the walkthrough's toy domain, the sheets.
5. **Adversarial review before a PR leaves draft:** `/code-review` at high
   effort or above.
6. **Every review finding becomes a corpus input, fixed or not** (or a test,
   where no corpus exists yet). A fixed finding gets an input that fails
   without the fix. An unfixed one gets an input whose case a gap
   marks as a known gap (#5): the gap says what is right and names the
   issue it waits on, and no update rewrites the case, so its committed
   outputs record today's behavior until a person removes the gap. Where
   there is no corpus yet, the test records today's behavior and names the
   issue.
7. **The tutorial shows the behavior. The walkthrough is no spec.**
   `TUTORIAL.md` shows hypercase working, a step at a time, and each step's
   snippets come from its runnable example under
   `walkthrough/sheets/tutorial/`. A change to something the tutorial shows
   changes the step and its example with it. `WALKTHROUGH.md` is kept for
   its material, and specifies nothing: don't add to it, don't correct its
   text, don't cite it for how hypercase should behave, and don't ask about
   it. CI fails when a snippet of either document differs from its example,
   so the update rewrites the walkthrough's snippets that a change moves,
   and nothing else changes it.
8. **What an update writes is never merged by hand.** An update writes
   everything under `testdata/hypercase/`: each package's or crate's
   registry, its corpus checks' findings, and a packed file per archive
   with its cases' outputs (a variant's included) and its perturbations'
   variants. It also writes the documents' snippets. People write the
   rest: code, every archive, and the documents' other text. In a merge
   conflict, take main's side of every file under `testdata/hypercase/`
   and of every snippet line, and resolve the rest case by case. Then run
   each language's update until it changes nothing, run the tests
   normally, and do what the run says of each output an update leaves in
   place, such as one the tests no longer produce or a case a gap marks.
9. **No local paths.** A path on the author's machine, in their home, a
   temp directory or a checkout, opens for no one else. So nothing
   committed or posted refers to one: not code, test data, docs, issues,
   PRs, review replies or commit messages. Say what the file shows, or how
   to make it. A file in the repository is named by its path from the
   repository's root. In output quoted from a program, each such path
   keeps only its part below the repository's root or the temp directory.

## Seams

`.thresh/thresh.yaml` declares the facts Go and Rust both state, as
[thresh](https://github.com/sdboyer/thresh) seams, and names the text that
restates them. The hooks in `.claude/settings.json` run thresh after each
edit and at the end of each turn. They say which seam an edit touched, and
what to check with it. They need Go and jq. `.thresh/thresh`, run from the
repository's root, runs the thresh `.thresh/go.mod` names. Thresh's
`init` writes it and the hooks, and nothing else changes them: to move to
another thresh, run that version's init from the repository's root,
`go run github.com/sdboyer/thresh@<version> init`. A test in `.thresh/`
fails where they differ from what the init of the thresh `.thresh/go.mod`
names writes.
