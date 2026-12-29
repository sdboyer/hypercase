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

Three behaviors surprise people converting existing code:

- `hypercase.T` owns a case's outcome. `T.Run` and `T.Parallel` panic, and
  `Skip` fails the case. Existing harness code that runs subtests can't run
  inside a case as it is. Find every such call during the dissection (A6).
- Every registered thing needs a description, and names are lowercase
  kebab-case words. Imported inputs with other naming schemes need a
  reversible name map.
- An archive can't hold a file that doesn't end in a newline
  (hypercase#275), and a checkout may rewrite line endings unless the
  project's `.gitattributes` says `*.txtar -text`. Count, in the corpus you
  will import and in its expectation files, the files with no final newline,
  with carriage returns and with invalid UTF-8, before you design the
  import.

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
- **What the entry point hands back.** The system's own entry point (a
  command line, a public API) may not expose a stage's product at all: a
  compiler's command line, say, that hands its program to test hooks only
  on its incremental path. Then a converter has to assemble the stage as the
  entry point does, and a test of the entry point itself checks that the
  two agree.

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

A stage that runs inside a later one (A4) has no product to hand on, and
there are two ways to test it; build both where you can:

- **A dump test over the later stage's product**, which sees the early
  stage's result as the system really produced it, but after later stages
  have changed it (a binder or checker setting flags on syntax nodes).
- **A converter that rebuilds the early stage's inputs** outside the later
  one, as standalone debugging tools often do, which isolates the early
  stage. Its rebuilt inputs can be wrong; the dump test over the later
  product is what shows it.

Read failures as a signature, not a chain: which tests fail together tells
the stage. A fault in the early stage fails its converter and most tests
after it; a fault in a late stage fails only the tests of its own outputs,
with every dump agreeing. hypercase lists the failing cases alike, so write
the signatures down for the people who read the failures.

Check every dump for values from process-wide state: counters, ids,
addresses, timings. A dump that prints one depends on what the process ran
before, which no single implementation's run notices (hypercase#279).
Normalize such values in the dump.

### A6. Tests

One test per output class or command. Give a test the same name in two
languages only where its outputs are meant to be byte-identical: the
descriptions and output declarations must match too. Keep the existing
expectation file names, so the outputs read as the files people already
know.

For each test, find what the code it calls needs from the test framework
(subtests, `Skip`, `Fatal`, the context), from the call graph. In Go, code
that takes a `*testing.T` can't run inside an ordinary case, whatever wrapper
you write: the `testing` package makes a `*testing.T` only inside its own
runner. A package that registers `hypercase.ChildProcess()` runs its cases in
a child process, where `T.Testing(f)` gives f a `*testing.T` of its own,
subtests and `t.Parallel` included (hypercase#270; on a branch when this was
written: check that it has landed).

Find, too, how the existing harness hands back its outputs. A harness that
only compares inside a helper (write a file where it differs from the
expectation, fail the test) returns nothing a hypercase test can commit.
Work out whether its outputs can be recovered without changing it, for
example because the helper's expectation is the output wherever it writes
no file: then each output is the written file if there is one, else the
expectation.

Check, too, whether the harness can run one input. A runner that only runs
everything its command-line filter selects can be steered by setting the
filter around the call, but then one case runs all of an input's
configurations, and a failure in any of them lands on that case.

### A7. Hooks

Map the system's error codes to `Codes`, its error positions to `Positions`,
its issue tracker to `IssueLinks`. Map existing negative tests to flaws.

### A8. Tolerance mapping

Every tolerance mechanism from the ledger maps to one of:

- Never applicable to this input: `Probe` declines it, with the same reason
  in each language.
- Wrong today: a gap naming its issue.
- Different by design, between two languages' cases of one test: a line in
  the input's `differences` section (hypercase#257, on a branch), naming
  the two cases, a document that explains the difference and the reason,
  as `evaluate/go evaluate/rust docs/cycles.md Rust names every cell on the
  cycle.` One line covers one test, so a difference that every stage's
  output shows takes a line per test. A line whose cases agree again fails
  the run as stale. A tolerance that depends on scheduling (output that
  varies from run to run) isn't a difference between languages; map it
  with the execution axes (A9).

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
without being perfunctory. An importer can always write provenance (where
the input came from, at which revision, what its variants are); what an
input is for exists only where the project already wrote it down, such as a
header comment on the test that reads the fixture. Use those, and say which
inputs have provenance alone.

### A11. Scale and cost

Cases × outputs × languages, storage, run time, CI shape, and the effect of
hypercase's dependencies on the project's build. Dumps of intermediate
stages can outweigh the outputs people read several times over; measure
them separately. hypercase runs one input at a time (concurrent inputs are
hypercase#263), so extrapolate the slice's run time linearly. Time the
harness built as the project's CI builds its tests: a Rust harness in a
workspace of its own doesn't inherit the project's profiles, and an
unoptimized compiler can run ten times slower than an optimized one. Compare
the result with what the project's runner costs today on the same inputs,
asking it for the same outputs (a runner's default can compare fewer), and
time the harness with its tests registered in groups, so the cost of what
the runner also does is apart from what it doesn't (dumps, repeated stages). Check what
the project's runner gives each test that hypercase doesn't: a process of
its own, a larger stack, a timeout. Find the inputs that depend on it by
running the project's runner with less (a smaller stack, a shorter timeout)
and diffing its results, then import those inputs into the slice: one crash
in a Rust harness ends the whole run, not one case. A Rust harness can run
`hypercase::main` on a thread with the stack it needs; concurrent inputs
(hypercase#263) choose their threads' stacks themselves (hypercase#280). With
concurrent inputs, an archive's cases still run in order, so the largest
archive bounds the run; time it with and without that archive.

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
  "use of internal package not allowed". Put the module's root above the
  corpus: `go test` doesn't recheck files outside the module before it
  reuses a cached pass, so archive edits outside it go unseen
  (hypercase#282). The reference's checkout stays outside it; run with
  `-count=1` after the pin moves.
- **A native adapter** that reads upstream's inputs in place, in upstream's
  layout and names, at a pinned revision (not built).
- **Imported inputs**: a subset copied in as txtar archives, with a
  reversible name map.
- **Imported outputs**: the reference's outputs taken as that language's
  files, with no local run of the reference.

Where upstream already commits the reference's outputs, add a witness: a
corpus check that the reference harness reproduces them byte for byte.

For a Rust harness, check how hypercase's dependencies interact with the
project's workspace. The `hypercase` crate pins `serde_json` exactly, with
`arbitrary_precision` (hypercase#276): in the project's workspace that
downgrades its serde_json, and Cargo's feature unification turns the feature
on for every crate in a test build. A Cargo workspace of the harness's own,
inside the project, avoids it. Seed its lockfile from the project's, so every
other shared dependency resolves to the project's version, and put its
dependencies under `[dev-dependencies]` when only its test target uses
them.

## Prove it on a thin slice

Before converting at scale, convert one thin slice end to end that exercises
every decision: a few dozen inputs chosen to cover each input type,
configuration, converter, test, cross-check, tolerance mapping and the
cross-repository shape. Inject a fault at each stage (then revert it) and
check that it shows where the design says it will. Measure the slice's
run time and storage and extrapolate to the full corpus.

Read each run's exit status, not its summary line: a Rust run can print
`test result: ok` and still fail on a corpus check that runs after its
cases (hypercase#278).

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

- Input types converging at a shared stage lose nothing by sharing its
  tests: one slice showed it for two input types and two dump tests, not in
  general.
- An input whose every run is configured (each configuration a variant) has
  no meaningful unconfigured base, and hypercase has no semantics for that
  base yet (hypercase#277).
- Differences by design need a marker on the cross-language comparison
  (hypercase#257).
- Execution axes (thread counts, alternate modes, alternate builds) are
  best a custom dimension (hypercase#102); tests plus cross-checks stand in
  until then.
- hypercase's outputs in their own subtree would let identical outputs in
  two languages share one git object (hypercase#248).
