---
name: convert-to-hypercase
description: Plan and carry out moving a project's existing tests onto hypercase. Use when someone wants to convert a test suite to hypercase, decide which of their tests should move, or test two implementations of one system (a port, a rewrite, a reference and its copy) as one hypercase matrix, including when the two live in different repositories.
---

# Converting a project's tests to hypercase

You are working with someone who knows their system well and hypercase not
at all. You bring hypercase. They decide what their tests mean.

A conversion succeeds or fails on the dissection, not the logistics: which
values are the system's critical types, how they flow between stages, which
stages become converters, and whether the suites form one connected matrix
or several separate ones. Where files go and how CI runs follow from that.
Do the dissection first, write it down, and put each decision that is the
person's to make to them with its trade-offs.

Before starting, read `TUTORIAL.md` end to end, and `rust/README.md` for how
a second language joins a matrix. Read hypercase's source at the version the
project will use, not your memory of it: features change quickly, and some
named below are open issues, not code.

## What existing tests become

| hypercase | What it is | What it usually replaces |
|---|---|---|
| input type (`decl.Type`) | a kind of input people write, one directory under the corpus root | a fixture format |
| input (txtar archive) | one input's files; its comment describes it | one fixture file or directory |
| test (`hypercase.Suite`) | runs over one input type and declares each output with a description | a runner, or one class of expectation file |
| output | a file under `out/<test>/<lang>/`, written by an update | an expectation, golden or baseline file |
| converter (`FileConverter`, `Converter`) | turns one input type into another and passes it downstream; a failing converter stops the tests after it (`stopped parse`) | an intermediate product, a pipeline stage |
| flaw (`decl.Flaw`) | a declared property of an input that a test reads with `t.Has` | "expect an error" flags, negative fixtures |
| gap | `<test>/<lang> <what is right> Waits on <issue>`: a case known to be wrong, which no update rewrites | known-failure lists, xfail, skip lists for bugs |
| variant | a hand-written edit of a base input, with its own `about` and flaws | near-duplicate fixtures, per-configuration runs |
| perturbation (`decl.Perturbation`) | one mechanical edit generating a variant of every input; `Probe` declines inputs it doesn't apply to | an invariant enforced by hand across fixtures |
| cross-check (`hypercase.CrossCheck`) | tests, by name or pattern, that must commit the same files for every input | "mode A gives the same result as mode B" checks |
| language | a native dimension: a test of one name in two languages is one test, and each language's normal run fails where their files differ, but for a case a gap marks | port-parity suites, oracles comparing two implementations |

A `decl.Project` adds hooks: `Codes` (error codes, which feed a coverage
check), `Positions` (where in the input an error points), `RenderError` and
`IssueLinks`.

Two behaviors surprise people converting existing code:

- `hypercase.T` owns a case's outcome. `T.Run` and `T.Parallel` panic, and
  `Skip` fails the case. Existing harness code that runs subtests can't run
  inside a case as it is. Find every such call during the dissection (A6).
- Every registered thing needs a description, and names are lowercase
  kebab-case words. Imported inputs with other naming schemes need a
  reversible name map.

## Trace relations with analyzers

Establish each relation below with a static-analysis tool, not with text
searches, and record which tool answered so someone else can rerun it:

- Package or crate graphs: `go list -deps -json`, `cargo metadata`.
- Who produces and consumes a type: gopls `call_hierarchy`, `references`,
  `implementation`; rust-analyzer's call hierarchy and references (an LSP
  client is enough when no editor is at hand).
- Which stages a test reaches: `golang.org/x/tools/cmd/callgraph` from the
  harness's entry points. Use `-algo=vta`: the static algorithm misses calls
  through interfaces and closures, which is how harnesses dispatch.
- One queryable graph per language, where that helps: SCIP indexes.
- Item-level maps between two implementations: structured port annotations
  in the code, parsed.

Search text only where no analyzer answers, and say so.

## The method

Write each step's result into one analysis document in the project, as you
go. The steps feed each other; revisit earlier ones when a later one
contradicts them.

### A1. Triage

Bucket every test surface into general categories. Count each bucket and
state what it is for. Then judge each bucket on two questions:

- How clearly does it map onto hypercase's concepts (the table above)?
- How clearly can you say what conversion makes better: the tests, the
  corpora, the diffs a reviewer reads?

Convert a bucket only when both answers are clear. Write the verdict and both
answers for each bucket: **convert**; **defer**, naming the hypercase
feature or project change it waits on; or **no**, saying why. This is the
step where the person learns hypercase, so make the mapping concrete, in
their system's terms.

Buckets that usually stay out: tests of a process boundary or foreign
interface, and per-module unit tests whose value is in their assertions
rather than in an output a person reads.

### A2. Ledger

For each bucket you convert, record: who writes the inputs; who writes the
expectations and how (by hand, from a reference implementation, by an update
command); which repository each lives in; which runner runs it; and every
tolerance mechanism (skip lists, known failures, accepted outputs, pass-count
floors, stale-output detection).

### A3. Critical types

List the values that cross a boundary between stages, in the system and in
its test harness. For each, ask:

- Does every implementation have it?
- Does it have a canonical, deterministic text rendering (a dump, a
  baseline)?
- Do people write it, or is it derived?

A type people write is an input type. A derived type with a dump in every
implementation is a candidate stage.

### A4. Flow graph

Draw input types → stages → outputs from the real dataflow (the call graph),
not from a conceptual pipeline. The two differ in predictable ways, so check
each stage for both:

- **Where it really runs.** A stage drawn early is often run on demand
  inside a later one (a compiler parsing and binding files while it builds
  its program), and the harness calls only the later one. The early stage
  then has no product to hand downstream.
- **What it really reads.** A stage that looks self-contained often reads
  configuration, or results of a later step, that the conceptual order
  places after it.

Mark the convergence points: types that two or more input types reach.
Input types that converge belong to one connected matrix, where every test
over the shared type runs over all of them. Create a convergence only where
the semantics really coincide.

### A5. Converters

A stage earns a converter when it has failure modes and a product of its own
(so failures localize to it), when two or more tests consume it, or when two
or more input types converge on it.

- A file converter writes a textual product under `via/<converter>/<lang>/`.
  Its product compares across languages, and suits a step that only feeds
  later ones.
- A value converter passes a value in memory. It must exist in every
  language that runs its downstream tests, so it suits real domain
  functions that every implementation has.

A stage that runs inside a later one (A4) is no converter: its dump becomes a
test over the later stage's product. The dump still localizes a failure
across implementations: where they agree on the early stage's dump and
differ on a later output, the difference started after it.

### A6. Tests

One test per output class or command. Give a test the same name in two
languages only where its outputs are meant to be byte-identical: the
descriptions and output declarations must match too. Keep the existing
expectation file names, so the outputs read as the files people already
know.

For each test, find what the code it calls needs from the test framework
(subtests, `Skip`, `Fatal`, the context), from the call graph. In Go, code
that takes a `*testing.T` can't run inside a case, whatever wrapper you
write: the `testing` package makes a `*testing.T` only inside its own
runner. Note each such entry point; it needs a hypercase change, not a
workaround.

Find, too, how the existing harness hands back its outputs. A harness that
only compares inside a helper (write a file where it differs from the
expectation, fail the test) returns nothing a hypercase test can commit.
Work out whether its outputs can be recovered without changing it, for
example because the helper's expectation is the output wherever it writes
no file.

### A7. Hooks

Map the system's error codes to `Codes`, its error positions to `Positions`,
its issue tracker to `IssueLinks`. Map existing negative tests to flaws.

### A8. Tolerance mapping

Every tolerance mechanism from the ledger maps to one of:

- Never applicable to this input: `Probe` declines it, with the same reason
  in each language.
- Wrong today: a gap naming its issue.
- Different by design: no mechanism exists yet (hypercase#257); record each
  one and its reason.

Pass-count floors disappear: the matrix shows every case.

### A9. Hyperproperties

Find what is enforced ad hoc across runs: determinism, equivalence between
modes, incremental against fresh results, order independence, alternate
builds. Map each to a perturbation with an equality claim, to a registered
cross-check, or to a custom dimension (hypercase#102, not built). Record what
hypercase can express today and what it can't.

### A10. Authoring before and after

Who writes what, where, by hand or by an update. What stops being hand work.
Where the mandatory descriptions come from for inputs imported in bulk,
without being perfunctory.

### A11. Scale and cost

Cases × outputs × languages, storage, run time, CI shape, and the effect of
hypercase's dependencies on the project's build.

## Two implementations in two repositories

hypercase assumes one repository: a corpus root must be inside the harness's
git repository, not reached through a link or a nested repository. A port
that follows a reference implementation upstream breaks that assumption:
the reference's inputs and its outputs live upstream, the port's outputs
downstream. Survey every shape, recommend one, prototype it in the slice,
and file a hypercase design issue (hypercase#212 and hypercase#248 hold the
related discussion):

- **A harness for the reference language inside the downstream
  repository**, depending on the reference as a library. Its registry then
  lands in the downstream repository, and the one-repository rule holds. In
  Go, a module whose path is under the reference module's path, with a
  `replace` to the reference's checkout, can import the reference's
  `internal/` packages: Go applies its internal-package rule by import path
  (golang/go#23970). Check it with a one-file package that imports one, and
  the same package under an unrelated module path, which must fail with
  "use of internal package not allowed".
- **A native adapter** that reads upstream's inputs in place, in upstream's
  layout and names, at a pinned revision (not built).
- **Imported inputs**: a subset copied in as txtar archives, with a
  reversible name map.
- **Imported outputs**: the reference's outputs taken as that language's
  files, with no local run of the reference.

Where upstream already commits the reference's outputs, add a witness: a
corpus check that the reference harness reproduces them byte for byte.

For a Rust harness, check how hypercase's dependencies interact with the
project's workspace: the `hypercase` crate pins `serde_json` with
`arbitrary_precision`, and Cargo's feature unification would turn that on
for every crate built with it (untested).

## Prove it on a thin slice

Before converting at scale, convert one thin slice end to end that exercises
every decision: a few dozen inputs chosen to cover each input type,
configuration, converter, test, cross-check, tolerance mapping and the
cross-repository shape. Inject a fault at each stage (then revert it) and
check that it shows first where the design says it will. Measure the slice's
run time and storage and extrapolate to the full corpus.

## What to hand back

- The analysis document, in the project: triage, ledger, types and flows,
  design, slice results.
- A hypercase issue for each feature the conversion needs and hypercase
  lacks, with the person's answers quoted verbatim. Claims about hypercase's
  behavior in them follow hypercase's rule 1: shown by a test, or labelled
  untested.
- The slice, on a branch.

## Open questions

Each of these shaped the method and none is settled yet:

- Dump tests over a shared product localize a failure across
  implementations as well as a chain of converters would (untested).
- A stage that runs inside a later one can still get a converter, by
  rebuilding its inputs outside the later stage (as standalone debugging
  tools often do). Comparing that converter's dump with the dump test over
  the later product would show where the rebuilt inputs are wrong
  (untested).
- Input types converging at a shared stage lose nothing by sharing its
  tests (untested).
- An input whose every run is configured (each configuration a variant) has
  no meaningful unconfigured base; hypercase has no semantics for that base
  yet.
- Differences by design need a marker on the cross-language comparison
  (hypercase#257).
- Execution axes (thread counts, alternate modes, alternate builds) are
  best a custom dimension (hypercase#102); tests plus cross-checks stand in
  until then.
- hypercase's outputs in their own subtree would let identical outputs in
  two languages share one git object (hypercase#248).
