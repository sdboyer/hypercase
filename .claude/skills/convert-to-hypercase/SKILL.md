---
name: convert-to-hypercase
description: Plan and carry out moving a project's existing tests onto hypercase. Use when someone wants to convert a test suite to hypercase, decide which of their tests should move, or test two implementations of one system (a port, a rewrite, a reference and its copy) as one hypercase matrix.
---

# Converting a project's tests to hypercase

The person you work with knows their system and not hypercase. They decide
what their tests mean. You bring hypercase.

Take hypercase's facts from hypercase, at the version the project uses, not
from memory or from this skill. Its source is where
`go list -m -f '{{.Dir}}' github.com/sdboyer/hypercase` or `cargo metadata`
says.

- What each concept is and how to declare it: `TUTORIAL.md` in that source.
  For Rust, the crate's documentation and its sheets walkthrough.
- What a corpus holds and how each case stands: `hypercase view --json`, and
  `hypercase find` for the gaps and inputs that match a failure, an error
  code or an issue.
- What a change did to the cases: `hypercase report --format text <a> <b>`
  between two revisions, or `hypercase view --base <rev> --json` for the
  working tree.
- Whether what you wrote is acceptable: run the tests and the update. Their
  messages name what is wrong and how to fix it.

hypercase may be unable to answer a question this skill asks, or to express
something the conversion needs. Record each such case for an issue (see What
to hand back). Don't work around it silently.

The conversion turns on the dissection:
- the system's critical types;
- how they flow between the system's stages;
- which stages become converters;
- whether the suites form one connected matrix or several.

Do the dissection first, and write it into one analysis document in the
project. Put each decision that is the person's to make to them, with its
trade-offs.

## Trace relations with analyzers

Establish each relation with a static-analysis tool, not a text search. Record
the tool, so someone can rerun it.

- Package and crate graphs: `go list -deps -json`, `cargo metadata`.
- Who produces and consumes a type: the call hierarchy and references in
  gopls or rust-analyzer.
- Which stages a test reaches, in Go: `golang.org/x/tools/cmd/callgraph -test
  -algo=vta ./...`. `-test` loads the test files, and VTA resolves calls
  through interfaces and closures, though not through reflection.
- The same in Rust: rust-analyzer's outgoing calls, followed from each test
  function. There's no whole-program call graph, so say where you stopped.

Search text only where no analyzer answers, and say so.

## The method

The steps feed each other. Revisit an earlier step when a later one
contradicts it.

**1. Triage.** Bucket every test surface, count each bucket, and state what it
is for. For each bucket, answer two questions:
- How does it map onto hypercase's concepts, in the system's own terms?
- What does conversion make better for the people who use these tests?
  Consider the corpus, the outputs a reviewer reads, how a failure is found
  and explained, and what stops being hand work.

A conversion needn't find more bugs. Running the same checks the project runs
today, with a clearer way to read and review them, is reason enough.

Give each bucket a verdict:
- **convert**;
- **defer**, naming what it waits on;
- **no**, saying why.

Tests whose value is in their assertions, rather than in an output a person
reads, usually stay out.

**2. Ledger.** For each bucket you convert, record:
- who writes its inputs;
- who writes its expectations, and how: by hand, from a reference
  implementation, or by an update;
- where each lives, and which runner runs it;
- every tolerance mechanism: skip lists, known-failure lists, accepted
  outputs.

**3. Critical types.** These are the values that cross a boundary between
stages, in the system and in its harness. Ask of each:
- Does every implementation have it?
- Does it have a canonical, deterministic text rendering?
- Do people write it, or is it derived?

A type people write is a corpus type. A derived type with a rendering in every
implementation is a candidate converter.

**4. Flow graph.** Draw corpus types → stages → outputs from the call graph,
not from a conceptual pipeline. For each stage, check three things:
- **Where it really runs.** It often runs on demand inside a later stage. It
  then has no product to hand on.
- **What it really reads.** It may read configuration, or later results, that
  the conceptual order puts after it.
- **What the entry point exposes.** The system's own entry point may not
  expose the stage's product at all.

Mark the convergence points: types that two or more corpus types reach. Those
corpus types form one matrix, and every suite over the shared type runs over
all of them. Create a convergence only where the semantics really coincide.

**5. Converters.** A stage earns a converter when either is true:
- it has failure modes and a product of its own;
- two or more suites consume it, or two or more corpus types converge on it.

A stage that runs inside a later one can be tested in two ways:
- **A suite over the later stage's product, rendering the earlier stage's
  part.** This is what the system really produced, but later stages may have
  changed it.
- **A converter that rebuilds the stage's inputs outside the later stage.**
  This isolates the stage, but the rebuild can be wrong. The first way checks
  it.

Decide with the person which to build.

Read failures as a signature: the set of suites that fail together tells you
the stage. Write the signatures down for the people who will read the
failures.

Check every rendering for values that come from process-wide state:
counters, ids, addresses, timings. Normalize them.

**6. Suites.** Write one suite per kind of output or command.
- Give a suite the same name in two languages only where its outputs are
  meant to be byte-identical.
- Keep the existing expectation file names as the output declarations.
- From the call graph, find what the code under test needs from its test
  framework: subtests, skipping, a framework-made test object. Check, in the
  package documentation, that a hypercase case provides it.
- Find how the existing harness hands back its outputs. One that only
  compares inside a helper returns nothing to commit. Work out whether its
  outputs can be recovered without changing it.
- Find whether the harness can run a single input.

**7. Hooks.** Map the system's error codes and error positions, its issue
tracker's links and its negative tests onto what the project declaration
offers.

**8. Tolerances.** Map each tolerance from the ledger to one of these:
- **Never applicable to an input:** the suite declines the input, giving the
  same reason in each language.
- **Wrong today:** a gap that names its issue.
- **Different by design between two languages:** what this version of
  hypercase offers for an intended difference, with the document that
  explains it. Otherwise, give each language's suite its own name.
- **Varies from run to run:** normalize the rendering, or fix the
  nondeterminism.

**9. Hyperproperties.** Find what is enforced ad hoc across runs:
- determinism;
- equivalence between modes;
- incremental against fresh results;
- order independence;
- alternate builds.

Map each to what hypercase can claim across runs: a cross-check, where two
suites must commit the same files, or a hypothesis over an input and its
variants. Record whatever neither expresses.

**10. Authoring.** Record who writes what before and after the conversion,
and what stops being hand work. Bulk-imported inputs also need their
mandatory descriptions:
- An importer can always write an input's provenance.
- What an input is for exists only where the project already wrote it down.

Say which inputs have provenance alone.

## Two repositories

The implementations may live in different repositories, such as a port that
follows a reference upstream. A corpus root must be inside the git
repository of the package that tests it (`Root`'s documentation says so).
So decide which repository holds the corpus and each language's harness.
Where the reference commits its outputs, add a corpus check that the
reference's harness reproduces them byte for byte.

Any shape that needs another repository's files in place needs hypercase to
change. Record it.

## Prove it on a thin slice

Before converting at scale, convert a thin slice end to end. Choose a few dozen
inputs that cover every corpus type, configuration, converter, suite,
tolerance mapping and cross-check.

- **Imports.** Before designing an import, round-trip a sample of the inputs
  through archives and compare the bytes. Names that hypercase refuses need a
  reversible map, and the update's refusals list them.
- **Faults.** Inject a fault at each stage, check that it shows where step 5
  predicts, then revert it.
- **Measurement.** Measure the slice's cases, bytes and run time.
  - Count renderings of intermediate stages apart, since they can outweigh
    the outputs people read.
  - Compare against the project's current runner on the same inputs, asked for
    the same outputs, built as CI builds it.
- **Isolation.** If the current runner isolates tests or sets limits on each
  one, find which inputs depend on that.
- **Exit status.** Read each run's exit status, not its summary.

## What to hand back

- The analysis document, in the project.
- A hypercase issue for each thing the conversion needed that hypercase
  couldn't do or answer.
  - Restate each need in the tutorial's sheets domain, with nothing from the
    person's project.
  - Any claim about hypercase's behavior is shown by a test, or labelled
    untested.
  - Let the person approve the text before you file it.
- The slice, on a branch.
