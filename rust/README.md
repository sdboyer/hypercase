# hypercase in Rust

A Rust implementation of hypercase, ported from the Go implementation at
commit `38d7609`, and being caught up with main at `95db1046`. Its
registries are format 16, and main's format 17, which `C9` brings. Where
the two read the same corpus, they are meant to write the same bytes: the
same registries, records, archives, transcripts and reports.

## Layout

`rust/` is a Cargo workspace of its own:

- `crates/hypercase`: the framework, the `hypercase` crate.
- `crates/hypercase-cli`: the `hypercase` command, with `report` and
  `strip`. Its `view` reads its flags and writes its help, and doesn't run
  yet.
- `crates/hypercase-selftest`: hypercase's self-tests. They run the Go
  implementation's test fixtures and compare each run with the transcript
  of the same test's run in Go.
- `crates/jenny`: the code generators, and the file-system interface,
  error type and quoting that hypercase shares with them.
- `crates/hypercase/walkthrough/sheets`: the sheets toy, the walkthrough's
  steps and the tutorial's, in Rust, as a workspace of their own.
- `third_party/hypercase`: the Go implementation's goldens at `95db1046`,
  on main, which the tests compare with. Its [README](third_party/hypercase/README.md)
  says what is there and how it is checked.

## Running the tests

In `rust/`:

```
cargo test --workspace
```

In `rust/crates/hypercase/walkthrough/sheets`:

```
cargo test
```

The self-tests build the `hypercase` command, and some run it, so the first
run takes a while.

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
name has `-` in place of `/`. A Go test renamed since `95db1046` is named
here, in its self-test and in `pending.txt`, by the name its vendored
transcript has. A transcript that no self-test replays would fail nothing,
so `unreplayed.txt` lists those transcripts, one per line, as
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

The goldens are newer than the port, so some tests wait on the part of
catching up that makes them pass, and some transcripts on the part that
ports their tests. A line of `pending.txt` or `unreplayed.txt` gives that
part as its reason, and a test outside the self-tests is ignored with the
reason `catch-up: <part>`. The parts are:

- `C8`: the view.
- `C9`: the language of the hypercase that runs a test, which main writes
  in the names of a case's sections, in gaps lines and addresses, and in
  its registries, format 17.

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

The registry's tests read the key paths of the current registry format,
`internal/registry/testdata/keys-<N>.txt`, from the Go tree too, since the
vendored goldens predate that format.
