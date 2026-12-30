---
name: convert-to-hypercase
description: Plan and carry out moving a project's existing tests onto hypercase. Use when someone wants to convert a test suite to hypercase, decide which of their tests should move, or test two implementations of one system (a port, a rewrite, a reference and its copy) as one hypercase matrix.
---

# Converting a project's tests to hypercase

The person you work with knows their system and not hypercase. They decide
what their tests mean. You bring hypercase.

Take hypercase's facts from hypercase, at the version the project will use,
not from memory or from this skill:

- What each concept is and how to declare it: `TUTORIAL.md`, and
  `rust/README.md` for a second language.
- What a corpus holds and how each case stands: `hypercase view`, with
  `--json` to read it, and `hypercase find` for the gaps and inputs that
  match a failure, an error code or an issue.
- What a change did to the cases: `hypercase report <a> <b>`.
- Whether what you wrote is acceptable: run the tests and the update. Their
  messages name what is wrong and how to fix it.

hypercase may be unable to answer a question this skill asks, or to express
something the conversion needs. Record each such case for an issue (see What
to hand back). Don't work around it silently.

The conversion turns on the dissection:
- the system's critical types;
- how they flow between stages;
- which stages hypercase should see;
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
- Which stages a test reaches: `golang.org/x/tools/cmd/callgraph -algo=vta`
  from the harness's entry points. The static algorithm misses calls through
  interfaces and closures.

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

Tests of a process boundary usually stay out. So do unit tests whose value is
in their assertions rather than in an output a person reads.

**2. Ledger.** For each bucket you convert, record:
- who writes its inputs;
- who writes its expectations, and how: by hand, from a reference
  implementation, or by an update;
- where each lives, and which runner runs it;
- every tolerance mechanism: skip lists, known failures, accepted outputs,
  pass-count floors, stale detection.

**3. Critical types.** These are the values that cross a boundary between
stages, in the system and in its harness. Ask of each:
- Does every implementation have it?
- Does it have a canonical, deterministic text rendering?
- Do people write it, or is it derived?

A type people write is an input type. A derived type with a rendering in every
implementation is a candidate stage.

**4. Flow graph.** Draw input types → stages → outputs from the call graph,
not from a conceptual pipeline. For each stage, check three things:
- **Where it really runs.** It often runs on demand inside a later stage. It
  then has no product to hand on.
- **What it really reads.** It may read configuration, or later results, that
  the conceptual order puts after it.
- **What the entry point exposes.** The system's own entry point may not
  expose the stage's product at all.

Mark the convergence points: types that two or more input types reach. Those
input types form one matrix, and every test over the shared type runs over
all of them. Create a convergence only where the semantics really coincide.

**5. Stages hypercase sees.** Read the tutorial's step on turning one input
type into another. A stage earns its own step when either is true:
- it has failure modes and a product of its own;
- two or more tests consume it, or two or more input types converge on it.

A stage that runs inside a later one can be tested in two ways:
- **A rendering taken from the later stage's product.** This is what the
  system really produced, but later stages may have changed it.
- **A rebuild of its inputs outside the later stage.** This isolates the
  stage, but the rebuild can be wrong. The first way checks it.

Decide with the person which to build.

Read failures as a signature: the set of tests that fail together tells you
the stage. Write the signatures down for the people who will read the
failures.

Check every rendering for values that come from process-wide state:
counters, ids, addresses, timings. Normalize them.

**6. Tests.** Write one test per output class or command.
- Give a test the same name in two languages only where its outputs are
  meant to be byte-identical.
- Keep the existing expectation file names.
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
- **Never applicable to an input:** the test declines the input, giving the
  same reason in each language.
- **Wrong today:** a gap that names its issue.
- **Different by design between two languages:** an accepted difference,
  with the document that explains it.
- **Varies from run to run:** an execution axis (step 9), not a difference.

Pass-count floors disappear, since the matrix shows every case.

**9. Hyperproperties.** Find what is enforced ad hoc across runs:
- determinism;
- equivalence between modes;
- incremental against fresh results;
- order independence;
- alternate builds.

Map each to a perturbation with an equality claim, or to a cross-check.

**10. Authoring.** Record who writes what before and after the conversion,
and what stops being hand work. Bulk-imported inputs also need their
mandatory descriptions:
- An importer can always write an input's provenance.
- What an input is for exists only where the project already wrote it down.

Say which inputs have provenance alone.

## Two repositories

The implementations may live in different repositories, such as a port that
follows a reference upstream. Then decide three things:
- where each language's harness runs;
- where the inputs come from;
- where each language's outputs are committed.

Shapes to weigh:
- the reference's harness inside the downstream repository, depending on the
  reference as a library;
- upstream's inputs read in place at a pinned revision;
- a subset of upstream's inputs imported;
- the reference's committed outputs taken as its language's files, without
  running it.

Where the reference already commits its outputs, add a corpus check that the
reference's harness reproduces them byte for byte.

## Prove it on a thin slice

Before converting at scale, convert a thin slice end to end. Choose a few dozen
inputs that cover every input type, configuration, stage, test, tolerance
mapping and cross-check.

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
- **What the current runner gives.** Find what it gives each test that the
  harness doesn't: a process of its own, a larger stack, a timeout. Run it
  with less and diff its results, then import the inputs that depend on
  what it gives.
- **Exit status.** Read each run's exit status, not its summary.

## What to hand back

- The analysis document, in the project.
- A hypercase issue for each thing the conversion needed that hypercase
  couldn't do or answer. Quote the person's answers verbatim. Any claim about
  hypercase's behavior is shown by a test, or labelled untested.
- The slice, on a branch.
