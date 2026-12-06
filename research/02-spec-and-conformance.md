# A spec of hypercase's format, and a conformance corpus

A port of hypercase to Rust is under way. For one corpus to serve two
implementations, both have to read and write the same archives and
registries, and judge them the same way. This note covers what defines the
format today, where the port already differs, what a spec has to fix, what a
conformance corpus is, and the order to build them in. Nothing here is
built. Section and key names follow the rename of transforms to
perturbations.

## 1. What defines the format today

Three things define it:

- **The Go code.**
  - `archive` gives the closed top level, the naming rule, which sections
    are hand-written, how a variant's input view is made, and the grammars
    of the outcome file and the `properties`, `gaps` and `declined`
    sections.
  - `internal/registry` gives the registry's keys, its format number, and
    how older formats are read (`ParseAny`, back to format 3).
  - `inputs.go` gives the inputs file.
- **`WALKTHROUGH.md`.** AGENTS.md rule 7 says "The walkthrough is the
  spec". It is a tutorial. It brings each piece in at the step that needs
  it, in Go, with snippets CI checks against the Go example. The outcome
  file, for example, is stated across steps 8 and 10, and gaps lines across
  steps 4, 7 and 10.
- **One format number.** The registry's `format` (10 at main) covers two
  things: the registry's keys, and what a revision commits in its archives.
  From format 5, every cell commits an outcome file. From format 10, a
  declined base commits its `declined` section. An archive carries no
  number of its own. It is read by the registries beside it.

## 2. Where the port differs from Go today

The port vendors Go's walkthrough, transcripts, fixtures and goldens at one
commit. Its self-tests compare its runs with Go's transcripts through a
rewrite table: about 80 exact-string rules, each with a reason and the number
of times it fires. A test fails a rule that fires any other number of times.
That table is today's conformance check, and it shows what a spec has to
settle:

- **Type identity.**
  - The registry names types by each language's own names: a corpus type's
    Go type, a lift's input and product, and what a suite consumes.
  - Go names them by import path, as in
    `github.com/sdboyer/hypercase/walkthrough/sheets/step09/sheetcorpus.Sheet`
    and `*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed`. The
    port names them by `std::any::type_name`, as in `step07::types::Sheet`
    and `sheet::Parsed`.
  - The key is `goType` in both.
  - About half the rules rewrite type names.
- **Framework messages.**
  - The toolchain's words change: `go test ./...` becomes
    `cargo test --workspace`, and a Go module's root becomes a Cargo
    workspace's.
  - A refused name reads differently: Go's `Register` refuses the
    declaration's string, and the port's name constructor names the rule.
    Eight rules rewrite these messages.
  - Several refusals Go makes at run time are, in the port, declarations
    that don't compile, so rules drop those blocks of Go's transcripts.
    Examples: a lift passed where a registration item goes, a suite with no
    run, and an `Inputs` other than its three values.
- **The test harness.**
  - Go has subtests and `-run` patterns. The port has the harness's names
    and filter.
  - Test files differ: Go's `<name>_test.go` against the port's
    `tests/<name>.rs`.
  - A table maps each selection.
- **Run output.** Go's self-tests read `go test -v`. The port adds a record
  stream: one JSON line per message and per result, about each node by its
  path, such as `["sheet", "loop", "resolve"]`. Go has none.

Over the walkthrough's toy, the rules rewrite only type names and the
commit hashes in one report. Every other byte of the toy's archives and
registries is Go's. Case names and the cell layout are the same in both.

## 3. What a spec fixes

The spec covers the data and the rule that judges it, not the API. A suite,
a probe or a registration is each language's own.

1. **The archive form.**
   - The txtar framing, and the closed top level: `in`, `out`, `via`,
     `properties`, `gaps`, `variant`, `perturbation`.
   - The naming rule.
   - Which sections are hand-written: decided by the name alone, never
     touched by an update.
   - A variant's input view: the base, with its `in/` files laid over it,
     less the paths its `delete` lists.
   - The `about`, `delete` and `declined` sections.
2. **The cell.**
   - The files under `out/<test>/`, and under a variant's prefix.
   - The outcome file: one line. The state comes first. A rejected cell
     adds its sorted codes and `; ` before any detail, a stopped cell adds
     its lift, and a skipped cell adds its reason.
   - The inputs file: per output file, the input paths it depends on, with
     line ranges.
3. **The hand-written grammars.**
   - The expected-error names: one per line, with no blank line, no repeat
     and no empty section.
   - Gaps lines: `<test> <text>`, and `perturbation/<name> <test> <text>`
     in the base's section only.
   - `declined`: one line, as an outcome's detail.
4. **The registry.**
   - Each key's meaning, apart from any language.
   - That includes type identity, which is language-specific today (section
     2), and `corpusRoot`, which is relative to the module root, a Go
     notion that the port reads as the workspace root.
5. **Cell addresses**, once #102 settles them. Gaps lines, findings, the
   report and cross-implementation claims all name cells.
6. **The expected-error rule.**
   - A cell is expected to err exactly when its case states a name its test
     lists.
   - A skip from a test with no probe disagrees with the rule, and a panic
     is never expected.
   - A gaps line freezes its cell.
   - Two implementations that parse alike but judge differently don't share
     a corpus.
7. **The update.**
   - What it writes, what it never writes (hand-written sections, frozen
     cells), and that a second update changes nothing.
   - Two implementations over one corpus write the same bytes, or each
     update undoes the other's.
8. **Versioning.** Which version a revision is at, and what a reader of a
   newer version does with an older one.

## 4. Spec or Go: which decides

- **Go is the reference.** The spec describes Go, and a difference is the
  port's bug unless the spec says otherwise.
  - Cheapest now. It is how the port already works.
  - Every accident of Go's becomes law: the port reproduces Go's behaviour
    as it finds it, bugs included. The spec trails the code.
- **The spec is normative.** Both implementations conform to it, and a
  difference is settled by reading the spec, then fixing the
  implementation or the spec.
  - Needs a spec kept in step with every format change.
  - Rule 7 changes: the walkthrough becomes a tutorial, checked against the
    spec. The port already keeps its own edition of the walkthrough,
    checked against its own toy.
- **The corpus is normative.** A behaviour is specified exactly when a
  conformance case shows it, and the prose describes the cases. Outside the
  corpus, Go is the reference.
  - This is rule 1 applied to the format: no claim without a test.
  - Gaps in the spec are visible: a behaviour with no case is unspecified,
    not implied.

## 5. A conformance corpus

**What it is.** Each case is an input to an implementation's format layer,
paired with the verdict expected of it:

| Kind | Input | Expected verdict |
|---|---|---|
| parse | an archive, a registry | accepted, with a neutral dump of the reading (cases, variants, input views, names stated, gaps); or refused, with the section, line and reason |
| judge | a registry, an archive, and a run's result for a cell | expected to err or not; agrees or disagrees with the rule; frozen or not |
| update | an archive, and the results of a run | the archive's bytes after the update; a second update gives the same bytes |
| older formats | a revision at an older format | its reading under today's reader |

**What it can't test.** The corpus runs no project's code, since the code
under test is the implementation's format layer. A case therefore supplies a
run's result as data: the files a test returned, and its error. Refusals at
registration are out too. Section 2 shows they're API, not format: some are
compile errors in one language and messages in the other.

**How an implementation runs it.** Each implementation ships a small driver
with three commands, `parse`, `judge` and `update`. Each reads one case and
prints its verdict in a neutral form. The corpus compares bytes. The port's
record stream is one candidate form for run-level verdicts. Go would need
the same.

**The report.**
- The report is a function of two revisions' committed files.
- With the format specified, it needs one implementation that reads the
  shared format. The view is the same.
- Its change taxonomy belongs in the corpus only if both implementations
  ship a report. The port does port it today.

**Versioning.**
- A case belongs to the format version it tests.
- An implementation declares which versions it reads and writes, and runs
  the cases for each.
- Another implementation takes the corpus at a version, so hypercase's
  versions need names it can take: tags, or the format number alone.

## 6. #102, and where a second implementation's cells live

- #102's question 1, the cell address, is part of the archive form. It
  goes into the spec and the corpus with everything else.
- #102's question 5 asks where a second implementation's cells live. There
  are three options:
  - **Per-implementation cells in one archive.** Both implementations read
    and write each other's archives and registries, so this needs the spec.
  - **An overlay tree** the second implementation owns, over a read-only
    shared corpus. It reads the first's cells, and the root-package check
    reads both trees' registries, so this needs the spec too.
  - **A copied corpus.** Each reads only its own, so this needs no spec.
    It is the port's state today: it copied the corpus at one commit and
    owns its cells from there. Merging the two suites is deferred.
- **Type identity comes first** under either of the first two. The
  root-package check reads every registry under a corpus root, and today
  two implementations' registries name one corpus type differently.
- **Equality claims across implementations** compare cells by address and
  layout, which the spec fixes.
- **The conformance corpus could itself be a hypercase corpus.**
  - Its cases would be archives, each implementation's driver a test, and
    #102's equality claims the statement that two implementations agree.
  - It is circular at the start: an implementation has to read archives
    before it can run that corpus.

## 7. Order

1. **The names first.** The perturbation rename is landing. #90 is
   settling the expected-error noun and `Rejects`, a word that collides
   with the outcome state `rejected`. Each one is a section name, a
   registry key or a grammar's keyword. A spec written before them is
   written twice, and a corpus written before them puts the old names into
   every implementation. The spec waits on #90.
2. **The spec of what is settled:** section 3's items 1 to 4 and 6 to 8.
3. **The corpus and Go's driver,** run in CI. The port runs the same
   corpus.
4. **#102's addresses and claims,** into both implementations through the
   spec.

#91, whether hypercase keeps codes natively, changes the outcome grammar and
the registry's `codes`. Hypotheses (#20) join the spec when their format
exists.

## 8. Questions

1. Which decides: Go, the spec, or the corpus (section 4)?
2. Do the framework's refusals of an archive or registry carry stable
   reasons, so a case can expect "refused for this reason" without Go's
   words? Or are Go's words normative?
3. How does the registry identify a type?
   - A neutral name: a corpus type's `dir` already names it.
   - Each implementation's names, keyed by implementation.
   - No type names at all.
4. Is the conformance corpus a hypercase corpus, with each driver a test
   and #102's claims as its statement (section 6)?
5. Does the report's change taxonomy, and the view's, belong in the
   corpus? Or is each one implementation reading the shared format?
6. Where do the spec and corpus live, and does hypercase cut tags so
   another implementation can take the corpus at a version?
7. Does rule 7 become "the walkthrough is checked against the spec"?
8. Does Go adopt a neutral run record, such as the port's record stream,
   so a run can be compared without `go test -v`?
