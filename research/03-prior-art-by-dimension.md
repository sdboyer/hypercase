# Prior art, by dimension

A running record of how other test systems handle what each of hypercase's
dimensions handles. It is written for "see also" sections the tutorial is
to gain, one per dimension; the tutorial has none yet. It grows as
comparisons are made.

A dimension here is one of three things, and each is listed below, with
"None collected" where no comparison has been made:

- a step of `TUTORIAL.md`;
- something `WALKTHROUGH.md` has that the tutorial doesn't cover;
- something proposed that neither has.

Each entry is marked:

- **checked**: read in the system's source or official documentation on
  the date given, at the place cited, or in a mirror of it where the
  source list says so. Line numbers are left out, since they move.
- **cited**: taken from another document here, which gives its own source,
  and not read again.

Nothing here comes from memory alone.

Sources, all read on 2026-12-13:

- **CUE**: `cuelang.org/go`, packages `internal/cuetxtar`,
  `internal/cuetdtest` and `internal/cuetest`, at v0.12.1 and at
  v0.19.0-0.dev.0.20261114170814-a0091b4a6b6a, called v0.19 below. The two
  differ, and an entry says which it was read at. Sample archive:
  `cue/testdata/eval/issue2550.txtar` at v0.12.1.
- **compiletest** (rustc's test runner): the rustc dev guide's
  [UI tests](https://rustc-dev-guide.rust-lang.org/tests/ui.html) and
  [directives](https://rustc-dev-guide.rust-lang.org/tests/directives.html)
  pages, and
  [`runtest.rs`](https://github.com/rust-lang/rust/blob/master/src/tools/compiletest/src/runtest.rs).
- **wptrunner** (web-platform-tests' runner): its
  [expectation data](https://web-platform-tests.org/tools/wptrunner/docs/expectation.html)
  page, and `evaluate_runs` in `tools/wptrunner/wptrunner/wptrunner.py`.
  Interop's scoring:
  [`interop-scoring/main.js`](https://github.com/web-platform-tests/results-analysis/blob/main/interop-scoring/main.js).
- **Chromium web tests**:
  [web tests](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/testing/web_tests.md),
  [expectations and baselines](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/testing/web_test_expectations.md)
  and
  [baseline fallback](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/testing/web_test_baseline_fallback.md).
- **protobuf conformance**:
  [`conformance_test.cc`](https://github.com/protocolbuffers/protobuf/blob/main/conformance/conformance_test.cc),
  `conformance_test_runner.cc` and `conformance.proto` beside it.
- **sqllogictest**: a mirror of its
  [about page](https://github.com/gregrahn/sqllogictest/blob/master/about.wiki).
  sqlite.org's own copy could not be fetched, so every sqllogictest entry
  is checked against the mirror.
- **Bowtie** (JSON Schema implementations):
  [`run.json`](https://github.com/bowtie-json-schema/bowtie/blob/main/bowtie/schemas/io/commands/run.json)
  and its
  [implementers' guide](https://docs.bowtie.report/en/stable/implementers/).
- **Scientist**: its [README](https://github.com/github/scientist).
- **CockroachDB**:
  [`pkg/util/metamorphic/constants.go`](https://github.com/cockroachdb/cockroach/blob/master/pkg/util/metamorphic/constants.go).
- **PIT**: [basic concepts](https://pitest.org/quickstart/basic_concepts/)
  and [FAQ](https://pitest.org/faq/). **StrykerJS**:
  [configuration](https://stryker-mutator.io/docs/stryker-js/configuration/).
  **Google**:
  [State of Mutation Testing at Google](https://research.google/pubs/state-of-mutation-testing-at-google/).
- **web-features**: its
  [Baseline](https://github.com/web-platform-dx/web-features/blob/main/docs/baseline.md)
  page.

## Dimensions the tutorial introduces

### Output files (step 2)

hypercase commits each expected output as a file, and an update rewrites
it.

| System | Where an expected output is kept | Its word for rewriting it |
|---|---|---|
| compiletest | a file beside the test, `test.stderr` | "bless" |
| Chromium web tests | a "baseline", `-expected.txt` | "rebaseline" |
| CUE | an `out/<name>` section of the test's archive | `CUE_UPDATE=1` |
| sqllogictest | inline in the script, after each query | "completion mode" makes a "full script" of a "prototype script"; "validation mode" checks one |

All checked.

### Inputs with their outputs in one file (step 3)

hypercase keeps an input and the outputs of every test that runs on it in
one txtar archive.

- **CUE** does the same, and is the nearest relative. One archive has the
  input files, then an `out/<Name>` section for each test function that
  reads it: among the sample's sections are `in.cue`, `out/compile` and
  `out/eval`. Checked, at v0.12.1.
- **sqllogictest** keeps each query and its result in one script. Checked.
- **compiletest** keeps outputs in files beside the input. Checked.

### Flaws (step 4)

In hypercase an input states its flaws by name, and each test reads them
to decide whether the code's error was expected.

- **compiletest**: the input states each expected error inline, at the
  line it is expected on, as `//~ ERROR`, or `//[rev]~ ERROR` for one
  revision. It states the error's text and place for that input; a flaw is
  a name many inputs share. Checked.

### Gaps (step 5)

A gap commits a failing hypercase with its outputs and its failure's text. The
run passes while both stay as committed, and fails when either changes or
when the hypercase passes.

| System | How a known failure is recorded | When it stops failing |
|---|---|---|
| protobuf conformance | a line in `failure_list_<lang>.txt`: the test's name, and the start of its failure message | the suite fails: "is in the failure list, but test succeeded. Remove its match from the failure list." A different message fails too. |
| wptrunner | `expected: FAIL` in a metadata file for the test, optionally for one product | the run fails, unless `--no-fail-on-unexpected-pass` is given |
| compiletest | `//@ known-bug: #N` in the test, which "should still include other normal directives and stdout/stderr files" | the test fails: "a sentinel that will fail if the bug is incidentally fixed" |
| Chromium web tests | by preference a new baseline, checked in "even though that file may be codifying errors"; for a test that can't be rebaselined, a `TestExpectations` line: a bug, modifiers, the test, an expectation such as `[ Crash ]` | under a baseline, the output is compared as any is. Under a `TestExpectations` line, a pass isn't counted as a regression; the test "will still be run, so that we can notice if it doesn't actually crash". |
| CUE | for a second implementation's difference, hand-written `diff/todo/pN` and `diff/explanation` sections; at v0.19 also `@test(todo)`, inline | v0.12.1 fails: "todo file … exists without changes". v0.19's harness has no such check: a separate program, `gc.go`, removes the `out/` and `diff/` sections no test writes, and the inline form logs a warning. |
| Bowtie | the implementation's harness answers `skipped`, with a message and an issue's URL | nothing notices |
| sqllogictest | `skipif <db>` or `onlyif <db>` on a record | nothing notices |
| Scientist | for a second implementation's difference, an `ignore` block | nothing notices |

All checked. compiletest and Chromium commit the failing output, as a gap
does, so a change to it fails. The protobuf list also stores the start of
the failure's message, which is the nearest thing to a gap's `failure`
file.

### Morphisms (step 6)

None collected.

### Variants (step 7)

None collected.

### Perturbations (step 8)

- **QuickCheck**. Cited from `TUTORIAL.md`, step 8.
- **Metamorphic testing** (Chen et al., 1998) and **CheckList**'s
  invariance and directional tests (Ribeiro et al., 2020). Cited from
  `00-corpora-and-categories.md`.

### Reading a change (step 9)

None collected.

## What `WALKTHROUGH.md` has beyond the tutorial

### Codes, classifiers and corpus checks (step 8)

None collected.

### Reverse maps (step 11)

- **Data attribution** in machine learning: influence functions and
  datamodels estimate which training examples shaped an output, where a
  reverse map is declared. Cited from `00-corpora-and-categories.md`.

### Properties and hypotheses (step 12)

- **CheckList**, weak supervision's labeling functions (**Snorkel**), and
  preregistration. Cited from `00-corpora-and-categories.md`.

### Parameters (step 6)

A test's parameters are fixed in Go.

- **Hyperparameters**, fixed for one evaluation; varying them is a sweep.
  Cited from `00-corpora-and-categories.md`.
- See also "Another test over the same input, sharing code" below.

## Proposed, in neither

### One behaviour implemented twice

Two implementations of one behaviour, run over the same inputs, are meant
to give the same result for every case. hypercase has no name or support
for this yet. The working word for the second implementation is a
**substitute**; it isn't settled.

**Where each side's results are kept.** All checked; CUE's at both
versions.

| System | The first's results | The second's, where it agrees | The second's, where it differs |
|---|---|---|---|
| CUE (`Fallback`) | `out/eval` | nothing; an own section equal to the fallback's is stale, and fails | a full `out/evalalpha` section, a generated diff section, and the hand-written notes above |
| compiletest compare modes | `test.stderr` | nothing; it looks for `test.<mode>.stderr`, then `test.stderr` | `test.<mode>.stderr` |
| Chromium virtual test suites | the base test's baseline | nothing; `optimize-baselines` deletes a baseline equal to the one it falls back to | its own baseline under `virtual/<prefix>/` |
| web-platform-tests | none: the tests carry their assertions | nothing | a metadata file for that product |
| protobuf conformance | none: expected results are compiled into the tester | nothing | a line in that language's failure list |
| Bowtie | none: the test cases carry the expected validity | nothing | nothing, beyond the run's report |
| sqllogictest | inline results, which every engine is checked against | nothing | a separate record under `skipif` or `onlyif` |
| Scientist | none stored: the control's result is what the caller gets | nothing | a published mismatch |
| CockroachDB metamorphic constants | the ordinary tests' expectations | nothing | an ordinary test fails; stderr names each constant that left its default |

CUE's doc comment on `Fallback` states the aim: "The feature can be used
to have two implementations of the same functionality share the same test
sets."

**One reference, or peers.** All checked.

- **One implementation is the reference:** CUE (the "fallback", the
  matrix's "default"), compiletest (the "base test"), Chromium virtual
  test suites (the "base"), sqllogictest (the "reference database
  engine"), Scientist (the "control", against a "candidate").
- **No implementation is:** web-platform-tests (each browser is a
  "product"), Bowtie, protobuf conformance (a "tester" drives each
  "testee"). Interop compares "aligned" runs, those at one revision of the
  tests, and scores a test by the lowest pass fraction across browsers,
  with a test one browser lacks scored 0.

**Running an implementation in another language.** Both checked.

- **protobuf conformance**: the testee reads a length-prefixed
  `ConformanceRequest` on stdin, and answers a `ConformanceResponse` on
  stdout.
- **Bowtie**: JSON commands, `start`, `dialect`, `run` and `stop`, over a
  container's stdin and stdout.

**Which cases the second implementation bears on.** The working word is
its **reach**; it isn't settled. All checked.

- **Observed** only by mutation tools. PIT selects tests by per-test line
  coverage ("coverage targeting"), and reports a mutant no test covers as
  "No coverage". StrykerJS does the same with `coverageAnalysis: perTest`.
  Google generates no mutant on a line without statement coverage.
- **Declared** by:
  - CUE: at both versions, the matrix each test function picks. At v0.19,
    also `#skip-<name>` in an archive, read by the harness. At v0.12.1,
    also a tag a test function reads itself, such as `#brokenInV2`.
  - compiletest: `ignore-compare-mode-*` and `only-compare-mode-*`.
  - Chromium: `VirtualTestSuites` lists each suite's `bases`.
- **Answered at run time by the implementation itself** in protobuf
  conformance and Bowtie: it replies `skipped`.
- **Not known** for CockroachDB's constants, which apply to the whole
  process.

### Another test over the same input, sharing code (#144)

- **compiletest revisions**: `//@ revisions: a b` runs one test file once
  per revision. Each revision has its own expected-output file,
  `test.a.stderr`, and none falls back to an unrevisioned file. Checked.
- **Compare modes, virtual test suites and metamorphic constants**, filed
  above, vary a flag or a setting too: the rustc guide says compare modes
  "run all tests with different flags from what they are normally compiled
  with". They are filed under "One behaviour implemented twice" because
  each expects the base's output unless told otherwise. A revision expects
  nothing of the kind. Checked.

### Mutants

- **PIT**: "mutation operators", or "mutators"; a mutant is "Killed",
  "Survived" or has "No coverage"; "equivalent mutations". Checked.
- **StrykerJS**: "mutator"; Killed, Survived, NoCoverage, Ignored.
  Checked.
- Mutation testing at Google, SQLite and CockroachDB. Cited from
  `01-perturbing-the-code.md`, which is on the draft PR #81 and not on
  main.

## Checked and found otherwise

Each of these is easy to assume, and wrong. All checked.

- CUE's harness reads no `#todo` tag from an archive. At v0.12.1 it reads
  `#skip` and `#noformat`; at v0.19, among others, `#skip` and
  `#skip-<name>`.
- CUE's diff section is named `diff/-out/evalalpha<==>+out/eval`, but its
  `-` lines are `out/eval`'s.
- CUE's older evaluator is out of the matrix at v0.19. Archives in the
  module with a `diff/-out/evalalpha<==>+out/eval` section number 155 at
  v0.12.1, and 7 at v0.19.
- compiletest doesn't delete a compare mode's file that has become equal
  to the plain one, and its guide says no compare mode is checked in CI
  for UI tests.
- sqllogictest's `hash-threshold` shortens a long result to a hash. It is
  no tolerance.
- Baseline, the web-features status, isn't computed from
  web-platform-tests' results.
- CockroachDB's build tag is `metamorphic_disable`, which turns the
  constants off.
