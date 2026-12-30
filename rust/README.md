# hypercase in Rust

A Rust implementation of hypercase, ported from the Go implementation at
commit `38d7609`, and caught up with the Go implementation in this
repository: no test waits on code not yet ported. Every line of
`pending.txt` and `unreplayed.txt` gives `form` as its reason, for a Go
case that Rust's types make impossible to write, or that they write
differently (see "Tests that can't pass"). Rust's registries are format
24, as Go's are. Where the two read the same corpus, they are meant to
write the same bytes: the same registries, records, outputs, transcripts
and reports.

## Layout

The Cargo workspace's root is the repository's root, where its
`Cargo.toml` and `Cargo.lock` are, beside Go's `go.mod`. So Go and Rust
name corpus roots from the same directory (hypercase#212). The workspace's
crates are under `rust/`:

- `crates/hypercase`: the framework, the `hypercase` crate.
- `crates/hypercase-cli`: the `hypercase` command, with `find`, `report`,
  `strip` and `view`.
- `crates/hypercase-selftest`: hypercase's self-tests. They run the Go
  implementation's test fixtures and compare each run with the transcript
  of the same test's run in Go. Its `corpus` test target runs Rust's
  suites over hypercase's own corpus (below).
- `crates/jenny`: the code generators, and the file-system interface,
  error type and quoting that hypercase shares with them.
- `crates/hypercase/walkthrough/sheets`: the sheets toy, the walkthrough's
  steps and the tutorial's, in Rust, as a workspace of their own.

## Go's goldens

The tests compare Rust's output with the Go implementation's goldens, which
they read from the Go tree, the repository's root:

- `testdata/`: the self-tests' fixtures, and the transcripts of Go's runs
  of them.
- `snapshot/testdata/`: an archive of the snapshot package's tests.
- `cmd/hypercase/testdata/`: the command's reports, view page and help.
- `internal/registry/testdata/`: the key paths of today's registry format.
- `walkthrough/sheets/` and the toy's harness directories,
  `testdata/hypercase/go/walkthrough~sheets~*/`: the goldens of each
  step of the sheets toy.

No Rust test writes them. Where Rust's output differs from Go's on purpose,
as in the names of types and paths, and in the language each hypercase
writes after a test's name, `rust` where Go's writes `go`, the rewrite
table of `hypercase-selftest` changes the text of Go's transcripts,
fixtures and toy goldens before the comparison. Its `rewrite_table` test
checks that each rule applies where it says it does.

## hypercase's own corpus

hypercase's own corpus is the workspace-root corpus, `testdata/<corpus>/` at
the repository's root, which Go's root package runs too. The `corpus` test
target of `hypercase-selftest` registers the suites `names`, over
`testdata/names/`, and `listing`, over `testdata/listings/`, with the
root-package check, which it registers from its crate by naming the
workspace root as its corpus root, `hypercase::root(".")`. It registers
`hypercase::concurrent_inputs()` too, so the corpus's inputs run at once,
as Go's root package's do. The suites `packages` and `corpus-roots` are
Go's alone: they test how Go finds its modules and packages.

A test of one name is one test in both languages, so `names` and `listing`
describe themselves, their outputs and their corpus types as Go's do, and
each of their cases commits the same files in both. The root-package check
of each language's normal run fails where they differ, but for a case a
gap marks in either language, and for two cases that a line of the input's
`differences` section says differ by design, citing the document that says
why. Rust's update writes Rust's files, its cases' outputs and its registry,
in its harness directory, `testdata/hypercase/rust/rust~crates~hypercase-selftest/`:

```
HYPERCASE_UPDATE_GOLDEN=1 cargo test --workspace
```

## Running the tests

At the repository's root:

```
cargo test --workspace
```

In `rust/crates/hypercase/walkthrough/sheets`:

```
cargo test
```

The self-tests build the `hypercase` command, and some run it, so the first
run takes a while. Every run at the root also builds the sheets toy twice:
`test_strip_toys` and `test_strip_toys_report_first`, of `hypercase-cli`,
each copy the toy into a new temp directory, and build it there in a target
directory of their own, and the report tests in each copy build the
`hypercase` command in another. The two take turns, so that one copy is on
disk at a time. On a Linux machine with 12 CPUs, they take about 3 minutes
in all, and up to about 10 GB of temp disk. A run stopped before they end,
as with Ctrl-C, leaves its copy behind, in a directory named
`hypercase-cli-test-<pid>-<n>` in the temp directory, `$TMPDIR` or `/tmp`,
for you to remove.

In the toy, the report tests build the `hypercase` command and their
scratch packages in `tmp/report-scratch` under the target directory, about
3.3 GB, which later runs reuse. Each makes its scratch repository in a temp
directory named `reporttest-<pid>-<n>`, which a stopped run leaves behind
too.

## Tests that can't pass

`pending.txt` lists the tests that can't pass in Rust, one per line, as
`<suite> <test> <reason>`. The suite `.` is hypercase's root package. The
reason is `form` or a part of catching up (below). The self-tests expect
a listed test to fail as its reason allows. They fail it when it passes,
so that its line is removed, and when it fails in another way:

- `form` marks a Go case that Rust's types make impossible to write, or
  that they write differently. The test runs to its end, so it must fail
  on its comparison with its transcript: its failure is the report of
  `Sandbox::done`, and one of the report's errors is that the run differs
  from the transcript. The other errors the test notes aren't checked.
- A part of catching up marks a test that waits on code not yet ported,
  which may fail anywhere, so any failure will do.

Each self-test replays the transcript of Go's test of the same name: it
compares its run with `testdata/transcripts/<test>.txt`, where a subtest's
name has `-` in place of `/`. A transcript that no self-test replays would
fail nothing, so `unreplayed.txt` lists those transcripts, one per line, as
`<transcript> <reason>`, each named by its file's name without `.txt`.
The reason is a part of catching up, or `form` followed by why. A
transcript whose test `pending.txt` lists needs no line: a test listed as
`form` compares, and one that waits on a part of catching up may fail
before it compares. The `replayed` test of `hypercase-selftest` fails on
a transcript that no self-test replays and neither list accounts for, and
on a listed transcript that a self-test replays or whose test
`pending.txt` lists, so that its line is removed. It
learns which transcripts were replayed from a run of the workspace's tests,
which records them in the directory `HYPERCASE_SELFTEST_REPLAYED` names, so
it is ignored by default. CI runs it after that run, as here, with a new,
empty directory:

```
HYPERCASE_SELFTEST_REPLAYED=<dir> cargo test --workspace
HYPERCASE_SELFTEST_REPLAYED=<dir> cargo test -p hypercase-selftest --test replayed -- --ignored
```

Where Go is ahead of the port, a test waits on the part of catching up
that makes it pass, and a transcript on the part that ports its test. A
line of `pending.txt` or `unreplayed.txt` gives that part as its reason,
and a test outside the self-tests is ignored with the reason
`catch-up: <part>`. A test that waits on more than one part gives one of
them, and once that part is ported, the next. A golden of Go's sheets toy
that the Rust toy doesn't match is listed in `WAITING`, in the
`walkthrough_goldens` test of `hypercase-selftest`, with the part it waits
on, and that test fails on a listed golden that the toy matches or that
Go's toy no longer has, so that its line is removed.

## Matching Go's output

Where the bytes must be Go's, the code that writes them is a module named
for the format, not a copy of a Go package's API: Go's `%q` quoting in
`jenny::quote`, Go's file-system error text in `jenny::fs::OsError`,
encoding/json's output in `hypercase::internal::json`, encoding/base64's
standard encoding in `hypercase::internal::base64`, the txtar format in
`hypercase::internal::txtar`, and cobra's help and usage text, with the
error text of pflag and of the strconv functions it calls, in the command's
`cobra` module. Where one differs from Go, its documentation says how.
The command's `url` module takes the URLs that `report --view-url` takes
in Go, as Go's net/url reads them, without a URL parser, and its
documentation says where the two may differ.

The view's page, `hypercase::internal::view::page`, has the Go
implementation's own script and style sheet, `internal/view/page/page.js`
and `page.css`, which it includes from the Go tree, so the two
implementations share them. It highlights a plain-text file and a CSV file
as Go's chroma does, byte for byte, and shows a file of any other
extension as plain text; its documentation says how its files are checked
against Go's.
