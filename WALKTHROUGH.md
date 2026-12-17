# Walkthrough

This walkthrough is hypercase's spec. It starts at a table test, which Go
developers already write, and adds one idea per step. It ends at hypotheses,
claims that relate many runs to each other.

A reader can stop at any step and use what it taught. Each step's idea is
useful without the later ones.

hypercase is one framework, with everything on. It has no levels to opt into.
A project that upgrades to a later commit carries what later steps add: an
`outcome` file per case (step 8), and `Inputs` on every output declaration,
with an `inputs` file per case that runs (step 11). Earlier steps' examples
keep running, and gain what later steps require.

Every step is shown in one toy domain, spreadsheet formulas, which step 1
introduces. Each step shows the Go an author writes at that step, against
the API the step adds. A name or format marked "proposed" is not
settled yet.

## 1. A table test

### Where a Go developer already is

A table test is a slice of rows, each with a name, an input and a want, and a
loop that runs each row with `t.Run`. The wants are written in Go. No
framework is involved.

### The toy

The toy is a small Go project (proposed) whose domain is spreadsheet
formulas. A sheet is a directory with one file per cell, named for the cell
(`A1`, `B1`), whose content is a number or a formula such as `=B1*2`. The package
`sheet` parses a sheet, resolves its references, evaluates it, prints its
formulas back, and imports CSV. Its command, `calc`, prints a sheet's values.
The domain package knows nothing of hypercase.

It lives under `walkthrough/` (proposed):

```
walkthrough/
  sheets/               a module: the sheets project
    go.mod
    sheet/              the domain package
    cmd/calc/
    step01/ … step11/   one example package per step
```

- The toy is a module of its own. Its `go.mod` requires hypercase through
  `replace github.com/sdboyer/hypercase => ../..`, so it builds against the
  checkout, and its dependencies stay out of hypercase's `go.mod`. CI runs
  `go test ./...` at the repository root and at the toy's root.
- Each step's example is a package of its own. From step 3, each step's
  directory is also that step's corpus root, so no two steps' archives meet.
- Trade-off: a module of its own keeps the toy's dependencies out of
  hypercase's `go.mod`, at the cost of a second `go test` run in CI. Through
  the `replace`, the toy builds only against the checkout, never a release.

### What the author writes

<!-- source: walkthrough/sheets/step01/evaluate_test.go -->
```go
// walkthrough/sheets/step01/evaluate_test.go
package step01

import (
	"maps"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

func TestEvaluate(t *testing.T) {
	tests := []struct {
		name  string
		cells map[string]string
		want  sheet.Values
	}{
		{
			name:  "twice",
			cells: map[string]string{"A1": "=B1*2", "B1": "3"},
			want:  sheet.Values{"A1": 6, "B1": 3},
		},
		{
			name:  "prices",
			cells: map[string]string{"A1": "4", "B1": "6", "C1": "=A1+B1"},
			want:  sheet.Values{"A1": 4, "B1": 6, "C1": 10},
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := sheet.EvalCells(tt.cells)
			if err != nil {
				t.Fatal(err)
			}
			if !maps.Equal(got, tt.want) {
				t.Errorf("got %v, want %v", got, tt.want)
			}
		})
	}
}
```

### How the files change

The example is one test file, `walkthrough/sheets/step01/evaluate_test.go`.

### What can now be seen

Pass or fail per named row. `go test -run 'TestEvaluate/twice' ./step01` runs
one row.

## 2. Goldens

### What step 1 leaves

Wants written in Go become unreadable once outputs grow, and a change of
behavior means editing them row by row.

### What the author writes

Each row's want moves to a file, a **golden**, under the example's
`testdata/`. The test compares each output with its golden byte for byte, and
an update switch rewrites the goldens. Step 2's switch is Go's conventional
`-update` flag (proposed). Trade-off: the flag sets up the problem that
step 3's variable solves, at the cost of teaching a switch the reader then
drops.

The test's rows keep their cells and lose their wants, and each row's output
is `values.Format()`, one line per cell:

<!-- source: walkthrough/sheets/step02/evaluate_test.go -->
```go
// walkthrough/sheets/step02/evaluate_test.go
package step02

import (
	"bytes"
	"flag"
	"os"
	"path/filepath"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

var update = flag.Bool("update", false, "rewrite the golden files")

func TestEvaluate(t *testing.T) {
	tests := []struct {
		name  string
		cells map[string]string
	}{
		{"twice", map[string]string{"A1": "=B1*2", "B1": "3"}},
		{"prices", map[string]string{"A1": "4", "B1": "6", "C1": "=A1+B1"}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			values, err := sheet.EvalCells(tt.cells)
			if err != nil {
				t.Fatal(err)
			}
			got := values.Format()
			golden := filepath.Join("testdata", tt.name+".golden")
			if *update {
				if err := os.WriteFile(golden, got, 0o644); err != nil {
					t.Fatal(err)
				}
				return
			}
			want, err := os.ReadFile(golden)
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(got, want) {
				t.Errorf("%s differs:\ngot:\n%s\nwant:\n%s\n"+
					"If the change is intended, run go test ./step02 -update and read the diff.",
					golden, got, want)
			}
		})
	}
}
```

### How the files change

The wants leave the table, and each row has a golden: `testdata/twice.golden`
and `testdata/prices.golden`. `go test ./step02 -update` writes them.
`testdata/twice.golden` lists each cell's value, in cell order (row by row,
then column by column):

<!-- source: walkthrough/sheets/step02/testdata/twice.golden -->
```
A1 6
B1 3
```

### What can now be seen

A change of behavior is a diff of files a reviewer can read, and accepting it
is one command.

## 3. Archives

### What step 2 leaves

Step 2 leaves each row's input in the table and its goldens in files of
their own, tied together only by names. And the flag covers one package. In a
module, `go test ./... -update` fails with
`flag provided but not defined: -update` in every package whose tests don't
define the flag, such as `step01`.

### What the author writes

An **input** is one input to the code under test. An **archive** is one
[txtar](https://pkg.go.dev/golang.org/x/tools/txtar) file containing one input:
its description, its input trees and its goldens. A **corpus** is a directory
of archives, `testdata/<corpus>/` under the **corpus root**. A **suite** is
the test that answers every archive of a corpus: its run reads an input and
writes the files to compare. A **case** is one input run through one test.

Proposed names: `hypercase.Suite` with its `Name`, `Description`, `Corpus`,
`Outputs` and `Run` fields; `hypercase.T`; `decl.Output`;
`hypercase.Register`; `hypercase.Root`, the option that passes a corpus root
as a path relative to the module root; `hypercase.RootPackage`, which
registers the root-package check (step 5); `hypercase.Test`; and
`decl.Project` with its `UpdateVar` field. `decl` is hypercase's package for
declarations. It doesn't import `testing`, so a project's declarations can
live in its ordinary packages. Trade-off: a project's commands can use its
declarations, at the cost of a second import in every test file.

A suite's type argument is the type it consumes. Through step 5 it is
`fs.FS`, the input's view, and the suite names its corpus as `Corpus`:
`sheet`, for the archives under `testdata/sheet/`. Step 6 adds the other
types a suite can consume.

The corpus root is the module root unless a package passes another with
`hypercase.Root`. The walkthrough's examples pass their own directory, so
each step's corpus stands alone. A project with one corpus at its module
root passes nothing. One package per corpus root registers
`hypercase.RootPackage()`. A project's own command finds the same corpus
root with `root.Find`, from its directory and the path the package
passes, or `.`. `snapshot.Create` writes an archive only into a corpus
directory that a registry of the corpus root declares, in a package with
tests, so a package's first update, which writes its registry, comes
before its first archive. With no archive yet, that update fails for each
suite the package registers, saying the suite applies to no input, and
writes the registry still.

<!-- source: walkthrough/sheets/step03/sheetcorpus/project.go -->
```go
// walkthrough/sheets/step03/sheetcorpus/project.go
package sheetcorpus

import "github.com/sdboyer/hypercase/decl"

var Project = decl.Project{
	UpdateVar: "SHEETS_UPDATE_GOLDEN",
}
```

<!-- source: walkthrough/sheets/step03/evaluate_test.go -->
```go
// walkthrough/sheets/step03/evaluate_test.go
package step03

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step03/sheetcorpus"
)

func init() {
	hypercase.Register(sheetcorpus.Project, hypercase.Root("step03"), hypercase.RootPackage(), evaluate)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		values, err := sheet.Eval(in) // the cells under sheet/
		if err != nil {
			t.Fatal(err)
		}
		t.WriteFile("values.txt", values.Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

Each output declaration also states `Inputs`: where in the input view its
files come from. Step 11 explains it, and the steps before it show it
without comment.

### How the files change

Each table row and its golden become one archive of the corpus `sheet`.
`testdata/sheet/twice.txtar`:

<!-- source: walkthrough/sheets/step03/testdata/sheet/twice.txtar -->
```
A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/evaluate/inputs --
values.txt
  in/sheet/A1
  in/sheet/B1
-- out/evaluate/outcome --
passed
-- out/evaluate/values.txt --
A1 6
B1 3
```

`out/evaluate/outcome` is the case's outcome, the test's verdict on it,
which step 8 adds to every case. `out/evaluate/inputs` says where each
output file comes from, the sections of the archive its declaration's
`Inputs` maps it to, which step 11 adds to every case that runs.

The package also writes its registry, `testdata/hypercase.json`, which lists
what it registers (step 5).

The project tells git that archives are not text, so no checkout rewrites
their line endings. Its `.gitattributes` is:

<!-- source: walkthrough/sheets/.gitattributes -->
```
*.txtar -text
```

Its `.gitignore` names the corpus root's lock, which an update takes
(step 5):

<!-- source: walkthrough/sheets/.gitignore -->
```
.hypercase.lock
```

### Rules

**The archive.**

- An input is one archive. Its file name, less `.txtar`, is the archive's
  name. A corpus's archives are `testdata/<corpus>/*.txtar` under the corpus
  root.
- The archive's **comment**, the text before its first `-- name --` line, is
  the input's description, in prose. It is required. It has no `key: value`
  lines: nothing in it names the input's type or sets a parameter.
- `in/<tree>/…` are the input's named trees, such as `in/sheet/`. The
  run sees one **input view**: everything under `in/`, with the prefix
  removed, as an `fs.FS`. `in/sheet/A1` is `sheet/A1` in the view.
- The top level of an archive is the framework's, a closed set: `in`, `out`,
  `via`, `flaws`, `properties`, `gaps`, `variant` and `perturbation`. Any
  other top-level name fails the run, so a typo such as `ni/sheet/A1` can't
  pass unread. Later steps give most of these names their meaning. `params`
  is reserved as a tree name under `in/` (step 6), and `checks` as a
  directory name under `testdata/` (step 8).

**The suite.**

- A suite has a name and a description, and its outputs are under
  `out/<suite>/…`. A **test** is something every input runs through, and a
  case is one input run through one test. Inputs and tests make a
  **matrix**, and each suite is a test. A package may register several
  suites over one corpus; step 3's example registers one, so its matrix has
  one test. Each test's outputs sit under its own `out/<suite>/`, so the
  archive's layout has room for any number of them.
- An archive carries no parameters. What the suite does is fixed in Go and
  said in its description, and so is anything it could vary (step 6 states
  the rule).
- Its run is `func(t *hypercase.T, in In)`: it receives the case's `T` and
  the input view. `T` embeds `testing.TB`, through which the run logs and
  fails as a Go test does: step 3's calls `t.Fatal` when the sheet can't be
  evaluated. It writes each output with `t.WriteFile`, at a slash path under
  `out/<suite>/`, and its stdout and stderr through `t.Stdout()` and
  `t.Stderr()`. `t.Archive()` names the archive.
- The framework expands inputs and tests itself. `T`'s `Skip`, `Skipf` and
  `SkipNow` fail the case, since a probe decides which inputs are for a suite
  (step 5), and `T.Run` and `T.Parallel` panic and fail it. Code that goes
  around `T` to the `testing.TB` it embeds gets undefined behavior.
- `t.FailNow`, and so `t.Fatal`, ends the run as `testing.T`'s does: no
  `recover` in the code under test stops it. As with `testing.T`, the run
  may call `T` from goroutines it starts, and `FailNow` only from its own.
  Those goroutines finish before the run returns, and its `t.Cleanup`
  functions run then, last registered first, however the run ended, and
  before the case's verdict, so a cleanup may fail the case. `t.Context()`
  is canceled just before they run. A call to `T` that comes after panics.
- What the run writes to `t.Stdout()` and `t.Stderr()` is compared as the
  `stdout.txt` and `stderr.txt` goldens. Each of those files exists when the
  run wrote to its stream. The process's `os.Stdout` is never replaced.
- A test that fails fails its case, in every run, updates included, and an
  update writes nothing for the case. The outputs it did write are still
  compared. Step 4 lets a `gaps` line mark such a case as a known gap.
- A case an update writes nothing for fails on its problems first. A normal
  run doesn't ask for the golden a file of it lacks, which no update would
  write, and a file that differs from its golden says the update writes
  nothing until those problems are fixed.
- `error.txt`, `stdout.txt` and `stderr.txt` directly under a test's
  directory are the framework's, and so are the names later steps add there:
  `failure` (step 4), `outcome` (step 8) and `inputs` (step 11). A run that
  writes a file at one of them with `t.WriteFile` fails its case.
- Making output deterministic, such as paths, times or addresses, is the
  run's job. The framework normalizes nothing.
- The suite is registered when its package is initialized, before any test
  runs. A test function runs what was registered, and registers nothing.
  Step 5 states the rule for everything a registry lists.

**Declared outputs.**

- Every output is declared with a description, `stdout.txt`, `stderr.txt`
  and `error.txt` included. An undeclared output fails the case.
- A declaration's pattern matches paths under the test's directory. A file
  that two declarations match fails the case, naming both.

**Comparison.**

- Each output is compared with the golden section of the same name, byte for
  byte. A missing final newline is a difference, and so is a line ending.
- An output with no golden fails, and an update writes it.

**Updates.**

- Updates use one environment variable, whose name the project supplies as
  `UpdateVar`. One variable covers every corpus in the project.
- An update is the whole module's: `SHEETS_UPDATE_GOLDEN=1 go test ./...`,
  at the module root. Every message and every instruction that tells a person
  to update gives that command.

**Who writes a section.** It can be read from the section's name alone.

| Hand-written, never touched by an update | Update-written |
|---|---|
| the comment, `in/**`, `flaws`, `properties`, `gaps` | `out/**`, `via/**` |

- Step 7 adds the variants' sections.
- No update changes `in/…`. Of the snapshot primitives (#12), the two that
  write an archive's inputs from a project's own code, `Create` and
  `RewriteInputs`, refuse to run during an update. `Serialize`, `Load` and
  `Extract` write no archive.

**Section order.** One total rule places every section.

- For the base, the input the archive's `in/` gives: its hand-written
  sections, in the order the person wrote them; then its update-written
  sections, `via/…` then `out/…`, each sorted by name. Step 7 extends the
  rule to variants.
- An input's hand-written sections sit together. A run fails on an archive
  where they don't.
- Where an update-written section goes depends only on names and on the
  hand-written sections, never on where it sat.
- A normal run fails on an archive whose update-written sections are
  anywhere else, and says to run the update. An update puts every
  update-written section in its place. That may move another package's
  section (step 5); it never changes that section's bytes.

**Orphans.**

- An **output** is a file under `out/`. An update never deletes one. An
  output the run no longer produces is an **orphan**: it fails every run,
  updates included, until a person removes it.
- What other cases read as input is not an output: a perturbation's inputs
  (step 7) and a lift's product under `via/` (step 10). An update replaces
  it whole.

**Regeneration.**

- What an update writes to a case depends only on the inputs and the code,
  never on committed outputs. Committed outputs decide whether a run fails,
  and, from step 4, that a known gap is left alone.
- `hypercase strip`, from `cmd/hypercase` (step 9), removes update-written
  sections, which it tells from hand-written ones by name alone. Every
  hand-written section keeps its bytes, and the sections left keep their
  order. A person runs it, never an update. It strips each archive under
  the corpus root's lock (step 5), and writes it by temp file and rename.
- With no flags it strips every archive under the corpus root, and removes
  the registries that record the root and the findings files in their
  packages' `testdata/checks/` (steps 5 and 8). It keeps a package's
  registry while any findings file of the package is left, so that strip
  run again finds it, and every registry while it leaves any `*.txtar`
  file as it was, for a problem of form, a failed write or a place that is
  no archive's, so that strip run again reads them as this run did.
  `--test <name>` limits it to a test's sections, at every level, and
  `--perturbation <name>` to those under a perturbation's variant (step 7).
  Either leaves the registries and findings files.
- `--root <dir>` names the corpus root, relative to the current directory
  or by an absolute path. Without it, strip takes the root that the
  registry of the package in the current directory records, or, at the
  module root with no registry there, the module-root corpus. Anywhere
  else it asks for `--root`, unlike the report (step 9), and so it does for
  a recorded root inside a module nested in the package's. Before it reads
  anything, it fails when the `testdata/` it reads first is a symbolic
  link: `--root`'s, or else the current directory's. Its line that says to
  run strip again then gives `--root` where it was given, naming the same
  directory, and, inside a module, away from its root, with no `--root`,
  says to name the root with `--root` if the current directory then has
  no registry. Otherwise, a line that says to run strip again gives the
  command, with `--root` unless strip ran at the module root on the
  module-root corpus and the registry there, if there is one, records that
  corpus: a strip may remove the registry that named the root, and one
  that names another root would find that one. A path a shell would read
  as other than itself is quoted.
- It leaves the cases a `gaps` line marks (step 4) in place and lists
  them, and `--gaps` strips those too. What it prints for each such case
  gives the command that strips it: `--test` with its test, and
  `--perturbation` for a case of a perturbation's variant. No flag limits
  strip to one archive or to a hand-written variant, so the command strips
  the test's other marked cases too. It leaves as it was, and lists with
  the reason, an archive with a problem of form, and one that isn't
  `testdata/<corpus>/<archive>.txtar` with both names under the naming
  rule and `<corpus>` other than `checks`, and then exits non-zero. It
  goes by location alone, so it strips an archive in a directory that no
  corpus type declares. It doesn't reach into a nested module or another
  corpus root under `testdata/`, and a symbolic link where it reaches,
  `testdata/` itself included, fails it before it removes anything. It
  reads any other package's `testdata/` through a link in its place, the
  current directory's under `--root` included, and removes a registry
  there that records the root, and the package's findings file, through
  the link (#57). Its last line is the update to run next.
- Stripping and then updating, repeated until an update changes nothing,
  reaches what updating the hand-written sections alone reaches, known
  gaps excepted: a known state.

**What an archive can't store** (proposed).

- Read from the source of `golang.org/x/tools/txtar` v0.52.0, and untested:
  `Format` adds a final newline to a section that lacks one, `Parse` gives
  every non-empty section a final newline, and a line of the form
  `-- name --` inside a section starts another when parsed. #4's tests
  settle these. So an output with no final newline, or with a line shaped
  like a section marker, can't be stored. Such an output fails its case,
  naming the file and the reason, and an update writes nothing for that
  case.
- Every write reads the archive back and compares each section with what it
  meant to write, so no section is ever written in a form that reads back
  differently.
- Trade-off: the alternative is an encoding that the archive package applies
  to such a section and reverses on reading. Failing keeps every archive
  readable as plain text, at the cost of a run normalizing such output
  before it can be compared.

**Names** (proposed).

- A name is lowercase ASCII letters and digits, in words joined by single
  hyphens, starting with a letter: `twice`, `open-quote`. The rule covers
  the names of archives, tests and corpus directories here, and flaw
  names (step 4), variant and perturbation names (step 7) and check names
  (step 8). Such a name never collides with another on a case-insensitive
  filesystem, never needs quoting in `-run`, and never contains the space that
  ends a test's name in a `gaps` line (step 4).
- A project can't narrow the rule. A parameter derived from an archive's
  name (step 6) follows a convention that accepts every name the rule
  admits.
- An input is named for its corpus's directory and its archive: the input
  `sheet/twice`. A case's subtest is named `<input>/<test>`:
  `TestCorpus/sheet/twice/evaluate`. `go test -run 'TestCorpus/sheet/twice/'`
  runs one input's cases. Two archives with one name in different corpora are
  two inputs with two names (step 10). Trade-off: no pair of archives has to
  be refused, at the cost of a longer name for every input.
- Trade-off: one strict rule everywhere keeps names safe on every
  filesystem and in every `-run` pattern, at the cost of names that can't
  carry case or punctuation. A test that derives a parameter from an
  archive's name has to accept every name the rule admits.

**Descriptions.**

- The archive's comment, the suite's description and each output
  declaration's description are required. A missing description fails the
  run, but does not stop an update from writing outputs. Each later step
  names what else needs a description, under the same rule.

### What can now be seen

- An input and what its cases produced, in one file. A change to an input
  is a diff of one file, which a reviewer reads in one place.
- One command updates every corpus in the module.
- A failure names the input and the test, prints both descriptions, and ends
  with what to do. For illustration:

  ```
  --- FAIL: TestCorpus/sheet/twice/evaluate
      sheet/twice: A1 is twice B1.
      evaluate: Evaluates every cell of the sheet.
      out/evaluate/values.txt differs (-golden +got):
      - A1 6
      + A1 6.0
        B1 3
      If the change is intended, run SHEETS_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.
  ```

**When to add an archive** (proposed): when an input makes a point no
existing archive makes. A further behavior of an existing input is another
output of the suite, or another suite, never a copy of the archive. From
step 7, an input that is an existing one with a file or two changed is a
variant of it. Trade-off: the corpus stays small and every test sees every
input, at the cost of a judgment call about what counts as a new point.

## 4. Errors and known gaps

### What step 3 leaves

At step 3 the test fails on every error, so an input the code should refuse
can't pass. Committing its `error.txt` doesn't help: committed outputs say
only that a run matches the last update, and regenerating them erases that.
So what makes an input one to refuse, such as a sheet with a cycle, is
stated by hand, as a flaw, where no update writes, and the test reads it to
decide whether the code's error is right.

### What the author writes

A **flaw** is a named fact about an input that the code under test should
refuse it for, such as `circular`: a sheet in which some formula refers back
to itself. The author declares flaws in Go and states on each input the
flaws it has, or, for a case whose right behavior is undecided, the flaw
its pending decision would most likely need. The test reads them with `t.Has`, fails with `t.Errorf` where
the code disagrees with them, and writes the code's error with
`t.WriteError`.

Proposed names: `decl.Flaw`, `T.Has` and `T.WriteError`.

`walkthrough/sheets/step04/sheetcorpus/project.go` declares the flaw,
beside the project:

<!-- source: walkthrough/sheets/step04/sheetcorpus/project.go#flaws -->
```go
var Circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}
```

`walkthrough/sheets/step04/evaluate_test.go` registers the flaw and
declares `error.txt`, which a case writes when the sheet can't be evaluated.
Its test fails when the code errs on a sheet that isn't circular, or
evaluates one that is:

<!-- source: walkthrough/sheets/step04/evaluate_test.go#suite -->
```go
func init() {
	hypercase.Register(sheetcorpus.Project, hypercase.Root("step04"), hypercase.RootPackage(), sheetcorpus.Circular, evaluate)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		values, err := sheet.Eval(in) // as in step 3
		if err != nil {
			if !t.Has(sheetcorpus.Circular) {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(sheetcorpus.Circular) {
			t.Error("evaluated a circular sheet")
		}
		t.WriteFile("values.txt", values.Format())
	},
}
```

### How the files change

An archive gains a `flaws` section, a `gaps` section, or both. Both are
hand-written. `testdata/sheet/loop.txtar` is circular, and its case passes:
the code errs, and the test reads `circular`:

<!-- source: walkthrough/sheets/step04/testdata/sheet/loop.txtar -->
```
A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- out/evaluate/error.txt --
A1 -> B1 -> A1: cycle
-- out/evaluate/inputs --
error.txt
  in/sheet/A1:1-1
  in/sheet/B1:1-1
-- out/evaluate/outcome --
passed
reads circular
```

`testdata/sheet/negative.txtar` records a known gap, a case whose test
fails: the code errs on a sheet that isn't circular. `out/evaluate/failure`
is what the test said:

<!-- source: walkthrough/sheets/step04/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
evaluate A negative number is valid, and evaluates to itself. Waits on sheets#3.
-- out/evaluate/error.txt --
A1: unexpected "-"
-- out/evaluate/failure --
can't evaluate the sheet: A1: unexpected "-"
-- out/evaluate/inputs --
error.txt
  in/sheet/A1:1-1
-- out/evaluate/outcome --
failed
reads circular
```

`hypercase.json` gains the flaw, and `evaluate`'s `error.txt`.

### Rules

**Flaws.**

- A flaw is declared in Go, with a name and a description, in the
  project's ordinary package, through `decl`. It is registered when the
  package is initialized. A flaw without a description fails the run.
- Flaw names are scoped to a corpus root (step 5). Two flaws with
  one name are refused at registration (step 5).
- An input states the flaws it has, by hand, in its `flaws`
  section, one flaw name per line. The one exception is a flaw stated for
  an undecided case (known gaps, below), which the input may not have. An
  input with no section has none. A name that no flaw declares fails the
  run.
- The `flaws` format (proposed): each line is exactly one name. A blank
  line, a name stated twice, and an empty section each fail the run, naming
  the archive and the line. Trade-off: a careless hand edit fails loudly,
  at the cost of no blank lines or comments to group names.

**The test's verdict.** The test decides what an error means, in every run,
updates included.

- `t.Has` reports whether the input states any of the flaws given, and
  records that the test read each. Each is a flaw the package
  registers, as it registers it. Any other is a misuse of `T`, which fails
  the case whether or not a `gaps` line marks it.
- The test fails with `t.Error` or `t.Errorf` where the code disagrees with
  what the input states: an error on a sheet that isn't circular, or values
  for one that is.
- `t.WriteError` writes the code's error as `out/<suite>/error.txt`, its
  text with a final newline; step 6 lets the project render it. Writing an
  error fails nothing. A test writes at most one error, and never a nil one.
  A suite whose test writes one declares `error.txt`.
- A case whose test fails fails its Go test, and an update writes nothing
  for it, unless a `gaps` line marks it (below). Its message quotes what the
  test said. No update makes a failing test pass.

**Panics.**

- A recovered panic fails its case in every run, updates included, whatever
  the input states, unless a `gaps` line marks the case. Its `error.txt` is
  the panic value only, never a stack, so it reads the same on every
  machine. From step 8 its outcome is `panicked`.

**Known gaps.**

- A **known gap** is one case known to be wrong, and found wrong by its
  test: the test fails, or panics. It is stated by hand, as a line in the
  input's `gaps` section: the test's name, then what is right and the issue
  it waits on. That text is required. A line marks one case, but for a line
  of the base's that marks cases of its variants (step 7). This is the one
  way to record a known gap.
- The `gaps` format (proposed): each line is the test's name, one space,
  then the text, to the end of the line. Text that is empty or starts with a
  space fails the run, as do a blank line and two lines for one case. The
  format also covers two lines of the base's `gaps` that mark cases of its
  variants (step 7): `perturbation/<name>`, one space, the test's name, one
  space, then the text, for a case of a perturbation's variant; and
  `variant/*` in the same place, for the cases of the hand-written variants
  that share the base's gap. A test's name has no `/`, so no two shapes read
  alike. Trade-off: one line per case keeps each gap greppable and forces
  terse text. The variants' lines sit in the base's `gaps`, where a person
  writes, at the cost of two more line shapes, and a `variant/*` line marks
  several cases, at the cost of saying which only by their `failure` files.
- The line marks the case as a known gap. While the case has committed
  files, no update writes to it. Its committed files, its `failure` file
  among them, are compared with what the run produces, and any difference
  fails the case, in every run, updates included. `failure` is what the
  test said, each message ending in a newline.
- A case the line marks whose test passes is **closed**: it fails, in every
  run, saying its gap is closed, and no update writes it.
- A case of a base or a hand-written variant whose test passes, as the
  code doesn't err on the input, where whether it should err waits on a
  decision, can't take a line as it is: the line would be closed. A person
  states, in the input's `flaws`, the flaw the decision would most likely
  need, one the case's test reads, so the case fails. They delete the
  case's files, and give it an ordinary line, whose text says what the
  flaw guesses is right and names the issue that decides. The next update
  writes the case, and the line marks it. Every other case whose test
  reads the flaw is judged by it too, and each that then fails takes the
  same steps. On a base, the flaw reaches the perturbations' variants as
  step 7 says: one that keeps it is judged by it, and one that neither
  gives nor keeps it declines the base. Where the decision goes the other
  way, a person withdraws the flaw, and each case lined for it, now
  closed, fails in every run until a person removes its line. Trade-off:
  no second kind of line, at the cost of a flaw that claims more than
  anyone knows, which everything that reads flaws takes as a fact, and of
  a person withdrawing it when the decision goes against it, which no run
  tells.
- A failing test's `failure` file, and from step 8 its outcome `failed` or
  `panicked`, are committed only on a case a `gaps` line marks. A marked
  case with no committed files is written by an update like any other.
- Upgrades are the one exception to the rule that no update writes a
  known gap. An update adds to a known gap a framework file the case lacks
  (`outcome` at step 8, `inputs` at step 11), only when the case's existing
  files match today's run and nothing else in the run keeps an update from
  writing the case. It never changes or removes a file the case has.
- A person resolves a failing known gap: remove the line (the gap is
  closed, and the next update writes the case), or delete the case's files
  (the wrong behavior changed shape, and the next update writes them).
- Any problem that keeps an update from writing a case, such as an output
  no declaration matches (step 3) or a failing classifier (step 8), fails a
  known gap first, and its message says an update writes nothing for the
  case. If the case's files match the run, those messages are all the case
  reports. If they differ, it also lists the differences, and promises no
  write: the problems keep an update from writing the case, and so does the
  line while it marks the case.
- A line naming a test that did not run on the input fails the run.
- No update writes or removes a `gaps` section.
- An update may move a known gap's sections into their place; it never
  changes their bytes.

**Descriptions.** Flaws, and the text of each `gaps` line, are required
under step 3's rule.

### What can now be seen

- Each input's flaws, stated where no update writes, and a test that reads
  them and fails when the code disagrees.
- Each known gap on the case it marks, saying what is right and which issue
  it waits on. The case's committed files record today's wrong behavior,
  what its test said among them, and any change to it fails until a person
  looks.
- For illustration, after a change that stops `evaluate` finding cycles:

  ```
  --- FAIL: TestCorpus/sheet/loop/evaluate
      sheet/loop: A1 and B1 refer to each other.
      evaluate: Evaluates every cell of the sheet.
      evaluate failed:
        evaluated a circular sheet
      Fix the code or the test. An update writes nothing for this case.
      out/evaluate/error.txt records an error, but the run has none.
      If the run should still write it, fix the code. If not, delete the section by hand; SHEETS_UPDATE_GOLDEN=1 go test ./... leaves it in place.
  ```

**When to declare a flaw** (proposed): for a fact about an input that
some test reads to decide what the code's error means. Name it for the fact
(`circular`), never for the test that reads it or the code it reports. One
fact is one flaw, however many tests read it. Trade-off: one flaw
per fact keeps the names few and shared across tests, at the cost of not
saying which test an input is aimed at; only `error.txt` says why a case
erred.

## 5. Suites and the matrix

### What step 4 leaves

Every suite runs on every input, all from one package over the corpus root.
A project tests more than one function or command over the same inputs: a
sheet is evaluated, printed back, and given to the `calc` command. Printing
back has nothing to show for a sheet with no formulas. And each of those is
tested in a package of its own, while step 4 says nothing of how packages
share one corpus root.

### What the author writes

Each function or command under test is a suite, in a package of its own,
and the packages share one corpus root. A **probe** decides whether an
input is for the suite: whether the suite can ever apply to it. Each
suite's test reads, with `t.Has`, the flaws that decide what its own
code's error means, and its package registers them.

Packages over one corpus root share its archives, and each writes only its
own tests' sections. The package that registers `hypercase.RootPackage()`
runs the **root-package check**, which reads every package's registry and
every archive, and reports what no test owns.

Proposed names: the suite's `Probe` field.

The example has three packages over one corpus root: the root package owns
`evaluate`, `format/` owns `format`, and `cli/` owns `calc`.

`walkthrough/sheets/step05/sheetcorpus/project.go` gains two flaws:

<!-- source: walkthrough/sheets/step05/sheetcorpus/project.go#flaws -->
```go
var Malformed = decl.Flaw{
	Name:        "malformed",
	Description: "Some cell holds neither a number nor a formula.",
}

var Dangling = decl.Flaw{
	Name:        "dangling",
	Description: "Some formula refers to a cell the sheet doesn't have.",
}
```

`walkthrough/sheets/step05/corpus_test.go`, the root package, registers the
root-package check and owns `evaluate`:

<!-- source: walkthrough/sheets/step05/corpus_test.go#evaluate -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step05"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		evaluate,
	)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		values, err := sheet.Eval(in)
		bad := t.Has(sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling)
		if err != nil {
			if !bad {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if bad {
			t.Error("evaluated a malformed, circular or dangling sheet")
		}
		t.WriteFile("values.txt", values.Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

`walkthrough/sheets/step05/format/corpus_test.go` owns `format`, whose probe
skips a sheet with no formulas. A sheet that parses is formatted whatever
its references do, so its test reads `malformed` alone:

<!-- source: walkthrough/sheets/step05/format/corpus_test.go#format -->
```go
func init() {
	hypercase.Register(sheetcorpus.Project, hypercase.Root("step05"), sheetcorpus.Malformed, format)
}

var format = hypercase.Suite[fs.FS]{
	Name:        "format",
	Description: "Prints each formula back in canonical form.",
	Corpus:      "sheet",
	Probe: func(in fs.FS) (why string, ok bool) {
		if !sheet.HasFormula(in) {
			return "no formulas", false
		}
		return "", true
	},
	Outputs: []decl.Output{
		{Pattern: "formulas.txt", Description: "Each formula cell and its formula, in cell order.", Inputs: sheetcorpus.Formulas},
		{Pattern: "error.txt", Description: "Why the sheet doesn't parse.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		p, err := sheet.Parse(in)
		if err != nil {
			if !t.Has(sheetcorpus.Malformed) {
				t.Errorf("can't parse the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(sheetcorpus.Malformed) {
			t.Error("parsed a malformed sheet")
		}
		t.WriteFile("formulas.txt", sheet.Format(p))
	},
}
```

`walkthrough/sheets/step05/cli/corpus_test.go` owns `calc`, which hands the
command its stdout and stderr:

<!-- source: walkthrough/sheets/step05/cli/corpus_test.go#calc -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step05"),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		calc,
	)
}

var calc = hypercase.Suite[fs.FS]{
	Name:        "calc",
	Description: "Runs the calc command on the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "stdout.txt", Description: "The sheet's values as CSV, one row per line.", Inputs: decl.AllInputs},
		{Pattern: "stderr.txt", Description: "A warning for each cell that divides by zero.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why calc failed.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		err := sheet.Calc(in, t.Stdout(), t.Stderr())
		if err != nil {
			t.WriteError(err)
		}
		switch bad := t.Has(sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling); {
		case err != nil && !bad:
			t.Errorf("calc failed: %v", err)
		case err == nil && bad:
			t.Error("calc ran a sheet it can't compute")
		}
	},
}
```

### How the files change

- An archive has every test's sections, each test's under its own
  `out/<suite>/`.
- Each package writes its own registry, `testdata/hypercase.json`, in its
  own directory.

`testdata/sheet/twice.txtar`:

<!-- source: walkthrough/sheets/step05/testdata/sheet/twice.txtar -->
```
A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/calc/inputs --
stdout.txt
  all inputs
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/calc/stdout.txt --
6,3
-- out/evaluate/inputs --
values.txt
  in/sheet/A1
  in/sheet/B1
-- out/evaluate/outcome --
passed
reads circular dangling malformed
-- out/evaluate/values.txt --
A1 6
B1 3
-- out/format/formulas.txt --
A1 =B1 * 2
-- out/format/inputs --
formulas.txt
  in/sheet/A1
-- out/format/outcome --
passed
reads malformed
```

`testdata/sheet/stray.txtar`. Every test reads the raw cells, so each one
meets the malformed cell and writes the same error, and each passes, since
the sheet states `malformed`:

<!-- source: walkthrough/sheets/step05/testdata/sheet/stray.txtar -->
```
D1 holds a word, which is neither a number nor a formula.
-- in/sheet/A1 --
4
-- in/sheet/B1 --
6
-- in/sheet/C1 --
=A1+B1
-- in/sheet/D1 --
total
-- flaws --
malformed
-- out/calc/error.txt --
D1: not a number or a formula: "total"
-- out/calc/inputs --
error.txt
  in/sheet/D1:1-1
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/evaluate/error.txt --
D1: not a number or a formula: "total"
-- out/evaluate/inputs --
error.txt
  in/sheet/D1:1-1
-- out/evaluate/outcome --
passed
reads circular dangling malformed
-- out/format/error.txt --
D1: not a number or a formula: "total"
-- out/format/inputs --
error.txt
  in/sheet/D1:1-1
-- out/format/outcome --
passed
reads malformed
```

`testdata/sheet/negative.txtar`. A known gap marks one case, and `calc`
errs on `-3` the same wrong way as `evaluate`, so its test fails too, and a
person adds a `calc` line to its `gaps`; without it, `calc`'s case fails its
Go test. `format`'s probe skips the sheet, which has no formulas:

<!-- source: walkthrough/sheets/step05/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
evaluate A negative number is valid, and evaluates to itself. Waits on sheets#3.
calc A negative number is valid, and evaluates to itself. Waits on sheets#3.
-- out/calc/error.txt --
A1: unexpected "-"
-- out/calc/failure --
calc failed: A1: unexpected "-"
-- out/calc/inputs --
error.txt
  in/sheet/A1:1-1
-- out/calc/outcome --
failed
reads circular dangling malformed
-- out/evaluate/error.txt --
A1: unexpected "-"
-- out/evaluate/failure --
can't evaluate the sheet: A1: unexpected "-"
-- out/evaluate/inputs --
error.txt
  in/sheet/A1:1-1
-- out/evaluate/outcome --
failed
reads circular dangling malformed
-- out/format/outcome --
skipped no formulas
```

The root package's registry, `step05/testdata/hypercase.json`, records the
update variable, the corpus root, that the package runs the root-package
check, that the project supplies `Positions`, the flaws it registers,
and `evaluate`: the type it consumes, `io/fs.FS`, its corpora, its path
from each, whether it has a probe, and its outputs, each with what its
`Inputs` states. Step 11 explains `positions` and
`inputs`. Its `types` and `lifts` stay empty until step 6, as do the
`lifts` of `evaluate`'s path, and `issueLinks` until step 9. `codes`,
whether the project supplies `Codes`, stays `false`, `evaluate`'s
`classifier` stays `null`, and `checks`, the package's corpus checks,
stays empty, until step 8. `properties`, the facts its hypotheses classify
inputs by, stays empty until step 12:

<!-- source: walkthrough/sheets/step05/testdata/hypercase.json -->
```json
{
  "format": 16,
  "updateVar": "SHEETS_UPDATE_GOLDEN",
  "corpusRoot": "step05",
  "rootPackage": true,
  "codes": false,
  "positions": true,
  "issueLinks": [],
  "flaws": [
    {
      "name": "circular",
      "description": "Some cell's formula refers back to itself, directly or through other cells."
    },
    {
      "name": "dangling",
      "description": "Some formula refers to a cell the sheet doesn't have."
    },
    {
      "name": "malformed",
      "description": "Some cell holds neither a number nor a formula."
    }
  ],
  "properties": [],
  "types": [],
  "converters": [],
  "suites": [
    {
      "name": "evaluate",
      "description": "Evaluates every cell of the sheet.",
      "consumes": "io/fs.FS",
      "corpora": [
        "sheet"
      ],
      "paths": [
        {
          "corpus": "sheet",
          "converters": []
        }
      ],
      "probe": false,
      "outputs": [
        {
          "pattern": "error.txt",
          "description": "Why the sheet can't be evaluated.",
          "inputs": "positions"
        },
        {
          "pattern": "values.txt",
          "description": "Each cell's value, one per line, in cell order.",
          "inputs": "func"
        }
      ],
      "classifier": null
    }
  ],
  "checks": []
}
```

`evaluate` has no probe, so its `probe` is `false`. `format`'s registry,
`step05/format/testdata/hypercase.json`, records `"probe": true`.

### Rules

**Suites and cases.**

- Tests are suites, and from step 6 lifts. A suite covers a class of
  outputs, or one command. A case is one input run through one test, and
  its outputs go under `out/<suite>/…`.
- A suite has a name, a description, a corpus, a probe, its declared
  outputs and a run. Step 3 says what the run receives.
- A suite's test reads the flaws it needs with `t.Has`, and its
  package registers each one it reads. Registration can't see what a test
  reads, so each call of `Has` is checked as it runs, and one that no
  input's run reaches is never checked.
- Test names are unique per corpus root, not per package or per corpus
  type.

**Probes.**

- A probe decides, from the input, whether the input is for the suite. It
  receives the input view and nothing else. When it says no, it gives the
  reason. A probe that says no without one fails the case. A suite with no
  probe is for every input.
- A case whose probe says no is **skipped**: it runs nothing.
- A suite that applies to no input fails the run, a suite whose corpus has no
  archives included.
- There is no way to skip a case by name. Probes decide applicability, and
  a test that calls `t.Skip` fails its case (step 3).

**Per case.**

- The test's verdict, the panic rule and known gaps apply per case. A
  `gaps` line names one test and marks that case alone.
- A skipped case is not judged, because it did not run.
- A panic in a probe is recovered and fails its case like one in a run.
- Orphans are judged per case, skipped cases included, so a suite that
  stops applying to an input fails until a person removes its outputs.
- An orphaned `stdout.txt`, `stderr.txt` or `error.txt` gets its own message:
  the run wrote nothing to stdout, wrote nothing to stderr, or wrote no
  error.

**Registration.**

- Everything a package registers is registered when the package is
  initialized, before any test runs: flaws, corpus types, lifts,
  suites, perturbations, the root-package check and corpus checks (step 8).
  Its registry lists them all. A test function runs what was registered,
  and registers nothing. So the registry and the orphan checks don't
  depend on `-run`.
- A refusal at registration, such as two flaws with one name, panics
  during package initialization with the message the framework would
  otherwise print. So it doesn't depend on `-run` either.

**The registry.** It is each package's `testdata/hypercase.json`.

- It lists everything the package registers, its corpus checks (step 8)
  included, each with its description, and for each test the type it
  consumes, the corpora it runs over, its path from each (step 6), for a
  suite whether it has a probe, and its declared outputs, each with what
  its `Inputs` states (step 11). It records
  the package's corpus root, whether the project supplies `Positions`
  (step 11), and whether the package runs the root-package check.
- It records the name of the project's update variable, for a tool to print
  the update command. No tool reads it yet.
- It carries a format version, which changes on any change to what the
  registry records.
- It is compared like a golden. An update writes it by temp file and rename.
- The report and other tools read it instead of parsing Go. Each later step
  adds to it.

**Shared corpora.**

- Every package over a corpus root shares its corpora,
  `testdata/<corpus>/*.txtar` (step 3).
- A package owns the tests it registers, and writes and judges only their
  sections. It reads the comment, `in/`, `flaws`, `properties` (step 12)
  and `gaps` as input.
- A normal run only reads.
- An update is a read-modify-write per archive under the corpus root's lock,
  `testdata/.hypercase.lock`, which git ignores: take the lock, re-read the
  archive, replace only the package's own sections, write a temp file,
  rename it over the archive, release the lock.
- At the re-read, a package compares the hand-written sections its cases ran
  on with those it re-read. On a difference it writes nothing to that
  archive and fails, saying to run the update again.
- The root-package check (below) runs in normal runs alone, so an update
  walks the corpus root's `testdata/` for symbolic links itself, before it
  takes the lock or writes anything. Its walk skips a nested module, as
  the check's does, but not another corpus root, which a registry in a
  package no test runs may record. On any link it reaches, `testdata/`
  itself included, the update writes nothing and fails, naming the link in
  the check's words. That includes some that no check reports: one in
  another corpus root's directory, outside that root's own `testdata/`. It
  fails too when the walk can't read a directory. A link made while the
  update runs is left to the next normal run's check.
- A temp file left by a killed write, beside an archive, a registry or a
  findings file, fails the run, naming it.
- An update is the whole module's. A per-package update is not supported.

**The root-package check.**

- It runs once per corpus root: for the module-root corpus, in the module's
  root package; for a corpus root passed with `hypercase.Root`, in the
  package that registers `hypercase.RootPackage()` for it. `hypercase.Test`
  runs it on the test itself, before the package's cases.
- It reads every registry under the root and every archive in the
  directories they declare, and fails on:
  - a test two packages register;
  - one flaw name with two different entries, which the packages
    declare differently, or which a stale registry records, as one edited
    by hand: the update, which rewrites the registries, ends the second;
    and so for a property name (step 12);
  - a second predicate for one property, in another package (step 12);
  - a section no registry claims, such as `out/<suite>/…` after that suite
    was removed, whose failure names `hypercase strip --root <dir> --test
    <suite>`, to run at the module root, then the update. `--root` names
    the corpus root, `.` for the module-root corpus: without it, strip
    takes the root the module root's registry records, which a stale one
    may record otherwise. The failure says the strip reaches the test's
    sections in every archive under the root, and, since strip leaves a
    case a `gaps` line marks, it says to remove first a line that marks
    one of theirs. Where the test's name breaks the naming rule, as in
    `out/Old/…`, no test can have it, and strip refuses it as
    `--test`, so the failure says to delete the sections by hand, or to
    run `hypercase strip --root <dir>` with no flags, which removes every
    section an update writes, then the update;
  - an archive whose name breaks the naming rule, as `Bad.txtar`: none of
    its cases run, and `hypercase strip` refuses it, so the check reports
    that alone, as strip words it, and names no strip for its sections;
  - a problem of an archive as a whole: a missing description, a top-level
    name outside the closed set, hand-written sections that don't sit
    together, a `flaws`
    line naming a flaw nothing declares, a `properties` line naming a
    property no registry lists (step 12), a `gaps` line naming a test
    no registry has;
  - a registry file whose directory has no `_test.go` file;
  - a registry it can't read, as one of another format version, whose
    failure says to run the update, which writes it, where its directory
    has a `_test.go` file, and to delete it where the directory has
    none, since no update writes it there;
  - a directory under `testdata/` that contains archives and that no
    registry declares;
  - a symbolic link under the corpus root's `testdata/`, `testdata/`
    itself included, whatever it names, but in a nested module or another
    corpus root, which the check doesn't reach: a run reads through one,
    where the check, `hypercase strip` and the report (step 9) don't.
- A declared directory that doesn't exist yet is fine.
- A package whose directory has no `_test.go` file owns and uses
  nothing, whatever its registry records. Any file whose name ends in
  `_test.go` counts, whatever it contains, but one whose name starts with `_`
  or `.`, which Go ignores. The check reads names, not build constraints,
  so a package whose only test file a constraint excludes counts as
  tested, and the result doesn't depend on the environment the check
  runs in. The check counts none of the registry's tests, lifts or
  perturbations (steps 6 and 7) as owned, its lifts as used, or the
  perturbations its corpus types list as needing an owner, and compares none
  of its lifts' entries with other registries' (step 10). The sections of
  its suites, its owned lifts and its listed perturbations stay claimed, so
  the registry's own failure is the one that reports them. A lift needs
  an owner when a package with tests uses it, and a perturbation when a
  package with tests lists it in a corpus type. One that needs an owner,
  and that only such packages own, fails as owned by no package, and the
  failure names them. The registry's root-package check, corpus
  types and flaws still count where the check compares registries,
  which is the stricter choice: a second root-package check, or a corpus
  type or flaw that another package declares differently, still
  fails.
- In a normal run, every package's run over a corpus root fails when no
  registry records a root-package check for that root.

**Failure messages.** Every failure message ends with what to do: fix the
code, run the update (giving the command), remove the orphan, or add the
description.

**Slow cases** (proposed). hypercase has no tag for slow cases, and `-short`
changes nothing about which cases run. A person selects cases with `-run`,
which leaves the others unjudged. Trade-off: from step 8 every skip writes a
committed outcome, so no `-short` skip can disagree with the files, at the
cost of no built-in fast lane.

### What can now be seen

- The matrix. One archive shows every test's outputs for its input, and a
  change shows, in the diff that causes it, how it moves other tests'
  outputs.
- Which test errs on what, and why that is right: `format` formats `loop`,
  and `evaluate` and `calc` err on it, each test reading in Go what the
  sheet states.
- What each package declares, in one file per package. A change to a
  description shows in the registry's diff.
- What no test owns: a section left behind by a removed suite fails the
  root-package check, by name.

**A suite, or another output of one** (proposed): another output when it
comes from the same call as the suite's other outputs, so it changes with
them; another suite when it calls something else, needs a different probe,
or reads different flaws. One suite per command or function under
test, and one declared output per class of thing it writes. Trade-off:
outputs that change together are judged together, at the cost of one case
failing when any of a suite's outputs changes.

**When to probe**: when the suite can never apply to the input. The matrix
pairs every suite with every input of its corpus, so some cases have
nothing to test: a sheet with no formulas gives `format` nothing to print.
Never skip an input the suite will cover later, or one the code should
refuse. If the code under test should err on the input, the input states a
flaw, and the test reads it (step 4). If the suite gets the input wrong
today, it is a known gap (step 4): a `gaps` line marks the case and names
the issue it waits on. Every run judges both: the first fails when the code
stops erring, and the second when its files change. A skipped case runs
nothing, so nothing checks the code on its input. Trade-off: a skip always
means there is nothing to test, at the cost of a `gaps` line, and the issue
it names, for each input a suite gets wrong today, where one probe could
skip them all.

## 6. Corpus types and lifts

### What step 5 leaves

Every suite reads the raw input and parses it itself. `stray`'s malformed
cell makes `calc`, `evaluate` and `format` err alike, three copies of one
error, and each of their tests reads `malformed`. A suite that only needs a
parsed sheet has no way to say so.

### What the author writes

A **corpus type** is a directory of archives, given a Go type. A **lift** is
a test that makes, from each input of one type, a value of the next, its
**product**, and a **stage** is the type a lift reaches. A suite's type
argument can now be a stage or a corpus type in place of `fs.FS`, and the
lifts that reach the type it consumes run first. A lift's run returns its
product, or an error that means only that the input has none. Whether
erring was right is the lift's own call, made through `t`, as a suite's
test makes it.

The sheets' ladder is `Sheet → *sheet.Parsed → *sheet.Graph`, through the
lifts `parse` and `resolve`.

Proposed names: `decl.Type`, `hypercase.Lift`, `hypercase.Own`,
`hypercase.Use`, and `decl.Project`'s `RenderError` field.

`walkthrough/sheets/step06/sheetcorpus/types.go` declares the corpus type and
both lifts:

<!-- source: walkthrough/sheets/step06/sheetcorpus/types.go#types -->
```go
type Sheet struct{ fs.FS } // in/sheet/A1, in/sheet/B1, …

var SheetType = decl.Type[Sheet]{
	Dir:         "sheet", // testdata/sheet/*.txtar
	Description: "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula.",
}

var Parse = hypercase.Converter[Sheet, *sheet.Parsed]{
	Name:        "parse",
	Description: "Parses every cell.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "The cell that is neither a number nor a formula.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in Sheet) (*sheet.Parsed, error) {
		p, err := sheet.Parse(in)
		switch {
		case err != nil && !t.Has(Malformed):
			t.Errorf("can't parse the sheet: %v", err)
		case err == nil && t.Has(Malformed):
			t.Error("parsed a malformed sheet")
		}
		return p, err
	},
}

var Resolve = hypercase.Converter[*sheet.Parsed, *sheet.Graph]{
	Name:        "resolve",
	Description: "Orders the cells so that each comes after the cells it refers to.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "The cycle, or the reference to a missing cell.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, p *sheet.Parsed) (*sheet.Graph, error) {
		g, err := sheet.Resolve(p)
		switch {
		case err != nil && !t.Has(Circular, Dangling):
			t.Errorf("can't resolve the sheet: %v", err)
		case err == nil && t.Has(Circular, Dangling):
			t.Error("resolved a circular or dangling sheet")
		}
		return g, err
	},
}
```

`walkthrough/sheets/step06/sheetcorpus/project.go` gives the project its
`RenderError`:

<!-- source: walkthrough/sheets/step06/sheetcorpus/project.go#project -->
```go
var Project = decl.Project{
	UpdateVar:   "SHEETS_UPDATE_GOLDEN",
	RenderError: renderError,
	Positions:   positions,
}

// renderError writes the error's text, then quotes each line it points at. A
// position about a file as a whole names only the file.
func renderError(in fs.FS, err error) []byte {
	out := []byte(err.Error() + "\n")
	for _, p := range sheet.Positions(err) {
		if p.Line == 0 {
			out = fmt.Appendf(out, "  %s\n", p.Path)
			continue
		}
		if line := lineAt(in, p.Path, p.Line); line != "" {
			out = fmt.Appendf(out, "  %s:%d: %s\n", p.Path, p.Line, line)
		} else {
			out = fmt.Appendf(out, "  %s:%d\n", p.Path, p.Line)
		}
	}
	return out
}
```

`walkthrough/sheets/step06/corpus_test.go` registers the corpus type, and
owns both lifts and `evaluate`:

<!-- source: walkthrough/sheets/step06/corpus_test.go#evaluate -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step06"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetType,
		hypercase.Own(sheetcorpus.Parse, sheetcorpus.Resolve, evaluate),
	)
}

var evaluate = hypercase.Suite[*sheet.Graph]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
	},
	Run: func(t *hypercase.T, g *sheet.Graph) {
		t.WriteFile("values.txt", g.Evaluate().Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

`walkthrough/sheets/step06/format/corpus_test.go` uses `parse` and owns
`format`:

<!-- source: walkthrough/sheets/step06/format/corpus_test.go#format -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step06"),
		sheetcorpus.SheetType,
		hypercase.Use(sheetcorpus.Parse), // computed here; parse's sections are left alone
		hypercase.Own(format),
	)
}

var format = hypercase.Suite[*sheet.Parsed]{
	Name:        "format",
	Description: "Prints each formula back in canonical form.",
	Probe: func(p *sheet.Parsed) (why string, ok bool) {
		if len(p.Formulas()) == 0 {
			return "no formulas", false
		}
		return "", true
	},
	Outputs: []decl.Output{
		{Pattern: "formulas.txt", Description: "Each formula cell and its formula, in cell order.", Inputs: sheetcorpus.Formulas},
	},
	Run: func(t *hypercase.T, p *sheet.Parsed) {
		t.WriteFile("formulas.txt", sheet.Format(p))
	},
}
```

`calc`, in `cli/`, consumes the corpus type itself, since it tests a command
on raw input: `hypercase.Suite[sheetcorpus.Sheet]`, with its outputs and
its run as in step 5.

### How the files change

- The ordinary package gains the corpus type and the lifts, in
  `sheetcorpus/types.go`. Each suite drops `Corpus`, consumes a stage or the
  corpus type in place of `fs.FS`, and reads only the flaws its own
  code's error turns on. `evaluate` and `format`, whose code no longer errs,
  read none, and drop their `error.txt` declarations.
- The step 3 to 5 examples run as written: a `hypercase.Suite[fs.FS]` that
  names its `Corpus` runs over that directory's raw input views, with no
  corpus type. No archive moves.
- A malformed input's error moves to the lift whose code meets it.
  Lifting stops at that lift, and the cases past it write no outputs, only
  the `outcome` step 8 adds, `stopped parse`. So their old outputs are
  orphans until a person removes them: `stray`'s `out/evaluate/error.txt`
  and `out/format/error.txt`, and the `inputs` beside each.
- A known gap moves with its error. `parse` now errs on `negative`'s `-3`,
  so lifting stops there, before `evaluate`, and a `gaps` line naming a
  test that didn't run fails. A person changes `negative`'s `evaluate`
  line to name `parse`, and removes `out/evaluate/error.txt` and
  `out/evaluate/inputs`, orphans like `stray`'s; the update removes
  `out/evaluate/failure`. `calc`'s case stays a known gap, and its
  `error.txt` now differs, since `RenderError` quotes the input, so a
  person deletes the case's files and the next update writes them.
- `error.txt` is what `RenderError` writes. Two new archives show its
  other form, an error about a file as a whole, which names only the file.
  `notes` has a file under `in/sheet/` that is not a cell, and its error
  names `sheet/notes`. `blank`'s `A1` is empty, with no line to point at,
  and its error names `sheet/A1`.
- `hypercase.json` lists each corpus type under `types`, with its Go type,
  and each lift under `lifts`, with its input and product types, whether
  the package owns it, whether it is a file lift (step 10), and its
  outputs. Each suite's `consumes` names the type it consumes. Each test's
  `paths` gives, for each corpus it runs over, the lifts its input passes
  through, nearest first: `resolve`, then `parse`, for `evaluate` over
  `sheet`.

`testdata/sheet/stray.txtar`. `parse` errs on the sheet once, and its test
passes, since the sheet states `malformed`; `calc` still reads the raw
cells:

<!-- source: walkthrough/sheets/step06/testdata/sheet/stray.txtar -->
```
D1 holds a word, which is neither a number nor a formula.
-- in/sheet/A1 --
4
-- in/sheet/B1 --
6
-- in/sheet/C1 --
=A1+B1
-- in/sheet/D1 --
total
-- flaws --
malformed
-- out/calc/error.txt --
D1: not a number or a formula: "total"
  sheet/D1:1: total
-- out/calc/inputs --
error.txt
  in/sheet/D1:1-1
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/evaluate/outcome --
stopped parse
-- out/format/outcome --
stopped parse
-- out/parse/error.txt --
D1: not a number or a formula: "total"
  sheet/D1:1: total
-- out/parse/inputs --
error.txt
  in/sheet/D1:1-1
-- out/parse/outcome --
passed
reads malformed
-- out/resolve/outcome --
stopped parse
```

`testdata/sheet/negative.txtar`:

<!-- source: walkthrough/sheets/step06/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse A negative number is valid, and evaluates to itself. Waits on sheets#3.
calc A negative number is valid, and evaluates to itself. Waits on sheets#3.
-- out/calc/error.txt --
A1: unexpected "-"
  sheet/A1:1: -3
-- out/calc/failure --
calc failed: A1: unexpected "-"
-- out/calc/inputs --
error.txt
  in/sheet/A1:1-1
-- out/calc/outcome --
failed
reads circular dangling malformed
-- out/evaluate/outcome --
stopped parse
-- out/format/outcome --
stopped parse
-- out/parse/error.txt --
A1: unexpected "-"
  sheet/A1:1: -3
-- out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- out/parse/inputs --
error.txt
  in/sheet/A1:1-1
-- out/parse/outcome --
failed
reads malformed
-- out/resolve/outcome --
stopped parse
```

### Rules

**Corpus types.**

- A corpus type is a directory. In Go it is a named `fs.FS` wrapper type,
  declared with its directory name and a description. Its archives are
  `testdata/<dir>/*.txtar` under the corpus root.
- Nothing in an archive names its type.
- No corpus type declares `checks`, the directory of corpus check findings
  (step 8).
- Corpus types are declared in `decl`, which doesn't import `testing`, so
  a project's commands use them too. Lifts are `hypercase`'s, since their
  runs receive a `T`, so a package that declares one, as `sheetcorpus`
  does, imports `testing` through it.

**Lifts.**

- Each lift is a test, whose case files go under `out/<lift>/`, so a
  malformed input is tested once, at the lift whose code meets it.
- A `hypercase.Lift[In, Out]` is a value lift: its `Run` is
  `func(t *hypercase.T, in In) (Out, error)`, and its product is the Go value
  `Run` returns. Step 10 adds file lifts. `t.Archive()` is the same for the
  base and every variant (step 7).
- The error `Run` returns means only that the input has no product: it is
  the case's `error.txt`, and every test past the lift is stopped there.
  Whether erring was right is the lift's own call, made through `t` and
  judged as a suite's test is. `parse` reads `malformed`, a cell that is
  neither a number nor a formula. `resolve` reads `circular`, and
  `dangling`, a reference to a missing cell. A lift calls no
  `t.WriteError`.
- A `t.Fatal` in `Run`, or any other end of it but a return, is a fault:
  the input has no product, and the lift's case fails whether or not a
  `gaps` line marks it. A panic leaves no product either.
- A lift has no probe. Its `t.Skip` fails its case, as a suite's does.
- A lift's `t.Cleanup` functions run when its input's Go test ends, after
  every case of the input, since the cases past the lift read its product,
  and its `t.Context()` is canceled just before they run. They come after
  the lift's verdict, so a call to `T` from one that writes, a failure
  among them, panics. A panic in one fails the input's Go test, which
  reports it, and the other inputs run on.
- A lift's case writes `error.txt` when its `Run` returns an error,
  `stderr.txt` when it writes to `t.Stderr()`, and each file it writes with
  `t.WriteFile`, such as a rendering of its product. Each is declared in its
  `Outputs`, as a suite's outputs are. They are its case's own, never part
  of its product. A lift writes no `stdout.txt`, and registration refuses
  a lift that declares one.
- A test that produces nothing new, such as "every reference names a cell
  that exists", is a suite over the value it tests. A lift always has a
  product: one that returns neither a product nor an error fails its case.
- Lifts share the suites' name space.
- A lift that no archive reaches yet is not a failure. A suite that no
  archive reaches still applies to no input, and fails (step 5).

**Stages.**

- Typed input is staged and lazy: an input keeps its raw view plus a
  memoized accessor per stage. A lift runs at most once per input, however
  many cases read its product.
- An input's cases run in test-name order, lifts as their readers need
  them.
- A lift's product is read-only to its readers.

**Suites by type.**

- A suite declares the type it consumes: one stage, or a corpus type for
  the raw trees, as for a command tested on bad input. It runs over every
  archive whose root type reaches that type.
- A `Suite[fs.FS]` names its `Corpus` (step 3), a directory that no corpus
  type declares, and runs over its archives' raw input views. A suite that
  consumes any other type names no `Corpus`: the type says which archives it
  runs over.
- There must be exactly one path to each consumed type, or the run fails
  before any case runs. The registry records that path, for each test
  and each corpus it runs over, as its lifts, nearest the test first. A
  test that consumes a corpus type records a path with no lifts, and so
  does a `Suite[fs.FS]` that names its `Corpus`.
- Probes are distinct from corpus types: the type decides what a suite
  receives, and the probe decides whether an input is for it.
- A suite's probe receives the value of the type the suite consumes, and
  nothing else. Its run receives that value where step 3's receives the
  input view.

**Ownership** (proposed). This step refines step 5's rules, under which a
package owns every test it registers.

- A package owns the suites it registers, directly or with `Own`, and the
  lifts it registers with `Own`, and writes and judges their sections.
- A lift is registered with `Own` or `Use`, never directly.
- `Use` takes lifts, and registers a lift only so its product is computed
  in process. A package that uses a lift neither writes nor judges the
  lift's sections.
- The root-package check fails on a test two packages own, in place of
  step 5's test two packages register, and on a lift that a package
  with tests uses and none owns (step 5's rule for packages with no
  tests). A suite named like the lift owns no lift, and the check fails on
  the two as a collision, since lifts share the suites' name space.
- A package that uses a lift reaches it from each corpus by the path the
  lift's owner records, so the lift's cases the owner writes are the ones
  the user's cases past it are built through. The root-package check fails
  on a lift a package uses from a corpus its owner doesn't run it over,
  and on one a package reaches by other lifts than its owner, as a copy of
  `parse` under another name, owned by the package that uses `resolve`,
  would. It fails once for each package, lift and corpus, and states the
  conflict: the user, the owner, the lift, the corpus, and the user's path
  from the corpus, with the owner's where it has one.
  - Over a corpus the owner doesn't run the lift over, the failure states
    the two ways the conflict ends: the owner runs the lift over the
    corpus by the user's path, or the user doesn't reach the lift from the
    corpus.
  - Over a path that parts from the owner's, it states the two ways: the
    user reaches the lift by the owner's path, or the owner by the
    user's.
  - It names no registrations: which ones make a way true turns on what
    else each package registers, and on the other packages that use the
    lifts. Making a way true may need other registrations to change, such
    as a lift that would then close a cycle or give a type a second path,
    and the failure says so. The cases of a lift a package stops owning,
    which no package writes then, are sections no registry claims, and
    the check names them too.
  - Where a way is true already, a registry is stale, and the failure says
    so. The update, which rewrites the registries, ends it.

**Where lifting stops.**

- When a lift on a case's path has no product for the input, lifting
  stops there, and the case is **stopped** at that lift: it writes no
  outputs, only its `outcome`, `stopped <lift>`, from step 8 on. Its old
  outputs are orphans, but for a `failure` file, which the update removes.
- A stopped case is not judged, because it did not run. So an input that is
  invalid in more than one way states each flaw, the first lift whose
  code meets one errs, and the cases past it run nothing.

**`RenderError`.**

- The project supplies `RenderError func(in fs.FS, err error) []byte`, which
  renders an error for `error.txt`. It receives the case's input view, so
  it can quote the input. Every error a suite's test writes and every error
  a lift returns goes through it. Without it, `error.txt` is the error's
  text.
- Its output ends with a newline; one that doesn't fails the case.
- A panic in it fails the case, and an update writes nothing for that case.
- The other hooks land with their first readers: `Codes` at step 8, and
  `Positions` at step 11.

**Parameters.**

- Parameters are fixed in Go, or derived from the archive's name by a fixed
  convention. No lift of this step uses the archive's name, and a file
  lift's jenny (step 10) receives its input alone.
- The archive's name, `t.Archive()`, is the one thing a test gets from an
  archive besides its input. It is the same for the base and every
  variant, so no variant varies a parameter.
- Fixed in Go is the choice that is easy to expand later: an `in/params/`
  tree can be added, where absent means today's fixed values.
  Archive-carried parameters would be hard to take back.
- Until that expansion, `params` is a reserved tree name: an archive with an
  `in/params/` tree fails, naming it.

**Descriptions.** Corpus types and lifts, and each of a lift's output
declarations, carry a description, under step 3's rule.

### What can now be seen

- Where on its ladder an input stops. `parse` errs on `stray`, once on the
  ladder, and the cases past it run nothing. `calc`, which reads the raw
  cells, errs on it too.
- What each test consumes, in the registry: `evaluate` reads a
  `*sheet.Graph`, and `calc` the raw sheet.
- Each error, quoting the input it points at.

## 7. Variants and perturbations

### What step 6 leaves

An input that differs from another by one line is a copy of the whole
archive, and nothing says which line matters. And each invalid input is
written by hand, though most are a valid input with one mechanical change,
such as a cycle added.

### What the author writes

An archive has several inputs: the **base**, which is `in/…` and which the
comment describes, and **variants** on it. A variant changes a file or two
of the base. A hand-written variant is written in the archive. A
**perturbation** is Go code that makes a variant from the base, and the
update writes its variant's sections. Its `Gives` and `Keeps` say what its
variant states, which a test's `t.Has` reads as it reads an archive's
`flaws`.

Proposed names: `decl.Perturbation` with its `Name`, `Description`, `Gives`,
`Keeps`, `Probe` and `Jenny` fields, and `decl.Type`'s `Perturbations` field.
The variant prefixes `variant/<name>/` and `perturbation/<name>/` are proposed.
Trade-off: the prefix says whether a person or an update wrote the variant,
at the cost of reserving two names, as top-level section names and as
test names, and of longer section paths.

A perturbation's `Jenny` is a
[jenny](https://pkg.go.dev/github.com/sdboyer/jenny): a named generator
function, which here generates the variant's whole input view from the
base. `walkthrough/sheets/step07/sheetcorpus/types.go` declares both
perturbations and lists them in the corpus type. Beside them, `view` gives each
file of the sheet that `sheet.Loop` or `sheet.MoveDown` returns as one of the
jenny's files:

<!-- source: walkthrough/sheets/step07/sheetcorpus/types.go#perturbations -->
```go
var Looped = decl.Perturbation[Sheet]{
	Name:        "looped",
	Description: "The first cell in cell order, row by row then column by column, replaced by a reference to itself, so the sheet has a cycle.",
	Gives:       []decl.Flaw{Circular},
	Probe:       func(base Sheet) (why string, ok bool) { return sheet.Loopable(base) },
	Jenny: jenny.For[Sheet]().New("looped", func(base Sheet) (jenny.Files, error) {
		return view(sheet.Loop(base))
	}),
}

var Renamed = decl.Perturbation[Sheet]{
	Name:        "renamed",
	Description: "Every cell moved one row down, A1 to A2, with every reference rewritten to the moved cell.",
	Keeps:       []decl.Flaw{Circular, Dangling},
	Probe:       func(base Sheet) (why string, ok bool) { return sheet.Movable(base) },
	Jenny: jenny.For[Sheet]().New("renamed", func(base Sheet) (jenny.Files, error) {
		return view(sheet.MoveDown(base))
	}),
}

var SheetType = decl.Type[Sheet]{
	Dir:           "sheet",
	Description:   "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula.",
	Perturbations: []decl.Perturbation[Sheet]{Looped, Renamed},
}

// view gives a sheet's every file as a perturbation's jenny returns them,
// by its path in the sheet's input view.
func view(fsys fs.FS, err error) (jenny.Files, error) {
	if err != nil {
		return nil, err
	}
	var files jenny.Files
	err = fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := fs.ReadFile(fsys, p)
		if err != nil {
			return err
		}
		files = append(files, jenny.NewFile(p, data))
		return nil
	})
	return files, err
}
```

One package owns each perturbation. The root package,
`walkthrough/sheets/step07/corpus_test.go`, adds both to its registration:

<!-- source: walkthrough/sheets/step07/corpus_test.go#register -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step07"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetType,
		hypercase.Own(sheetcorpus.Parse, sheetcorpus.Resolve, evaluate),
		hypercase.Own(sheetcorpus.Looped, sheetcorpus.Renamed),
	)
}
```

Every package that registers the corpus type registers the flaws its
perturbations give and keep. `walkthrough/sheets/step07/format/corpus_test.go`
adds `circular` and `dangling`, which `cli/` registers already, since its
test reads them:

<!-- source: walkthrough/sheets/step07/format/corpus_test.go#register -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step07"),
		sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetType,
		hypercase.Use(sheetcorpus.Parse), // computed here; parse's sections are left alone
		hypercase.Own(format),
	)
}
```

### How the files change

Archives gain variants. `testdata/sheet/twice.txtar` has two hand-written
variants and both perturbations' variants. Lifting stops before `evaluate` on
every variant but `perturbation/renamed`:

<!-- source: walkthrough/sheets/step07/testdata/sheet/twice.txtar -->
```
A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/calc/inputs --
stdout.txt
  all inputs
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/calc/stdout.txt --
6,3
-- out/evaluate/inputs --
values.txt
  in/sheet/A1
  in/sheet/B1
-- out/evaluate/outcome --
passed
-- out/evaluate/values.txt --
A1 6
B1 3
-- out/format/formulas.txt --
A1 =B1 * 2
-- out/format/inputs --
formulas.txt
  in/sheet/A1
-- out/format/outcome --
passed
-- out/parse/inputs --
-- out/parse/outcome --
passed
reads malformed
-- out/resolve/inputs --
-- out/resolve/outcome --
passed
reads circular dangling
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/calc/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/calc/inputs --
error.txt
  in/sheet/A1:1-1
  variant/cycle/in/sheet/B1:1-1
-- variant/cycle/out/calc/outcome --
passed
reads circular dangling malformed
-- variant/cycle/out/evaluate/outcome --
stopped resolve
-- variant/cycle/out/format/formulas.txt --
A1 =B1 * 2
B1 =A1
-- variant/cycle/out/format/inputs --
formulas.txt
  in/sheet/A1
  variant/cycle/in/sheet/B1
-- variant/cycle/out/format/outcome --
passed
-- variant/cycle/out/parse/inputs --
-- variant/cycle/out/parse/outcome --
passed
reads malformed
-- variant/cycle/out/resolve/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/resolve/inputs --
error.txt
  in/sheet/A1:1-1
  variant/cycle/in/sheet/B1:1-1
-- variant/cycle/out/resolve/outcome --
passed
reads circular dangling
-- variant/missing/about --
B1 is gone, so A1 refers to a cell that doesn't exist.
-- variant/missing/flaws --
dangling
-- variant/missing/delete --
sheet/B1
-- variant/missing/out/calc/error.txt --
A1: B1 doesn't exist
  sheet/A1:1: =B1*2
-- variant/missing/out/calc/inputs --
error.txt
  in/sheet/A1:1-1
-- variant/missing/out/calc/outcome --
passed
reads circular dangling malformed
-- variant/missing/out/evaluate/outcome --
stopped resolve
-- variant/missing/out/format/formulas.txt --
A1 =B1 * 2
-- variant/missing/out/format/inputs --
formulas.txt
  in/sheet/A1
-- variant/missing/out/format/outcome --
passed
-- variant/missing/out/parse/inputs --
-- variant/missing/out/parse/outcome --
passed
reads malformed
-- variant/missing/out/resolve/error.txt --
A1: B1 doesn't exist
  sheet/A1:1: =B1*2
-- variant/missing/out/resolve/inputs --
error.txt
  in/sheet/A1:1-1
-- variant/missing/out/resolve/outcome --
passed
reads circular dangling
-- perturbation/looped/in/sheet/A1 --
=A1
-- perturbation/looped/out/calc/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
-- perturbation/looped/out/calc/inputs --
error.txt
  perturbation/looped/in/sheet/A1:1-1
-- perturbation/looped/out/calc/outcome --
passed
reads circular dangling malformed
-- perturbation/looped/out/evaluate/outcome --
stopped resolve
-- perturbation/looped/out/format/formulas.txt --
A1 =A1
-- perturbation/looped/out/format/inputs --
formulas.txt
  perturbation/looped/in/sheet/A1
-- perturbation/looped/out/format/outcome --
passed
-- perturbation/looped/out/parse/inputs --
-- perturbation/looped/out/parse/outcome --
passed
reads malformed
-- perturbation/looped/out/resolve/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
-- perturbation/looped/out/resolve/inputs --
error.txt
  perturbation/looped/in/sheet/A1:1-1
-- perturbation/looped/out/resolve/outcome --
passed
reads circular dangling
-- perturbation/renamed/in/sheet/A2 --
=B2*2
-- perturbation/renamed/in/sheet/B2 --
3
-- perturbation/renamed/delete --
sheet/A1
sheet/B1
-- perturbation/renamed/out/calc/inputs --
stdout.txt
  all inputs
-- perturbation/renamed/out/calc/outcome --
passed
reads circular dangling malformed
-- perturbation/renamed/out/calc/stdout.txt --
,
6,3
-- perturbation/renamed/out/evaluate/inputs --
values.txt
  perturbation/renamed/in/sheet/A2
  perturbation/renamed/in/sheet/B2
-- perturbation/renamed/out/evaluate/outcome --
passed
-- perturbation/renamed/out/evaluate/values.txt --
A2 6
B2 3
-- perturbation/renamed/out/format/formulas.txt --
A2 =B2 * 2
-- perturbation/renamed/out/format/inputs --
formulas.txt
  perturbation/renamed/in/sheet/A2
-- perturbation/renamed/out/format/outcome --
passed
-- perturbation/renamed/out/parse/inputs --
-- perturbation/renamed/out/parse/outcome --
passed
reads malformed
-- perturbation/renamed/out/resolve/inputs --
-- perturbation/renamed/out/resolve/outcome --
passed
reads circular dangling
```

Where a perturbation declines a base, the update writes one section in place
of the variant's inputs, `perturbation/<name>/declined`, which says why.
`testdata/sheet/last-row-ref.txtar` states `dangling`, which `looped`
neither gives nor keeps, and `renamed`'s probe declines it, since its
reference is on the last row:

<!-- source: walkthrough/sheets/step07/testdata/sheet/last-row-ref.txtar -->
```
A1 refers to B1048576, on the sheet's last row, which the sheet lacks.
-- in/sheet/A1 --
=B1048576
-- flaws --
dangling
-- out/calc/error.txt --
A1: B1048576 doesn't exist
  sheet/A1:1: =B1048576
-- out/calc/inputs --
error.txt
  in/sheet/A1:1-1
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/evaluate/outcome --
stopped resolve
-- out/format/formulas.txt --
A1 =B1048576
-- out/format/inputs --
formulas.txt
  in/sheet/A1
-- out/format/outcome --
passed
-- out/parse/inputs --
-- out/parse/outcome --
passed
reads malformed
-- out/resolve/error.txt --
A1: B1048576 doesn't exist
  sheet/A1:1: =B1048576
-- out/resolve/inputs --
error.txt
  in/sheet/A1:1-1
-- out/resolve/outcome --
passed
reads circular dangling
-- perturbation/looped/declined --
the base states dangling, which looped neither gives nor keeps
-- perturbation/renamed/declined --
A1: B1048576 is on the last row, so it can't move down
```

`hypercase.json` gains each corpus type's perturbations, with `Gives`, `Keeps`,
whether each has a probe, and whether the package owns it.

### Rules

**Inputs.**

- The base is an input like any other.
- Variants are prefixed. A hand-written variant is `variant/<name>/…`, and a
  perturbation's variant is `perturbation/<name>/…`. The two kinds have
  separate name spaces.
- Inputs are named `<archive>`, `<archive>/variant/<name>` and
  `<archive>/perturbation/<name>` in subtests and in the report, after the
  corpus directory (step 3):
  `TestCorpus/sheet/twice/perturbation/looped/resolve`.
- So `variant` and `perturbation` are reserved test names. A suite or a lift
  given either is refused at registration.

**Hand-written variants.**

- Hand-written: `about`, which describes the variant; `in/**`, its overlay;
  `delete`; `flaws`; `properties` (step 12); `gaps`. Update-written:
  `variant/<name>/out/**` and `variant/<name>/via/**`.
- The overlay is laid over the base path by path: the same path replaces, a
  new path adds, and everything else is inherited.
- `delete` lists the base paths the variant removes, one per line, as paths
  in the input view (proposed). A line naming a path the base lacks fails, naming the
  path. So does a path that the variant both overlays and deletes.
- A variant whose input view equals the base's fails.
- A variant inherits none of the base's flaws, properties or gaps, but
  the base's `variant/*` lines (below): each input states its own, in
  `variant/<name>/flaws`, `variant/<name>/properties` and
  `variant/<name>/gaps`.

**Perturbations.**

- A perturbation is Go code, with a name and a description, that makes a
  variant's inputs from the base. It is part of its corpus type's
  declaration, so every package that runs the type has it.
- Every section of its variant is update-written: `in/**`, `delete`,
  `declined`, `out/**` and `via/**`. It has no hand-written section.
- It states `Gives` and `Keeps`. Its variant's flaws are its `Gives`,
  plus each `Keeps` flaw the base states, and `t.Has` reads them. When
  a test that read flaws fails on the variant, its message says how
  the variant's flaws come about, and names them.
- A base that states a flaw the perturbation neither gives nor keeps is
  declined automatically, with that as the reason.
- Its probe decides from the input only: it receives the base's input view,
  never flaw names or the archive's name, and gives a reason when it
  declines: one line, not empty, with no space at either end, and not
  shaped like a section marker, such as `-- x --`.
- Its `Jenny` makes the variant's input view from the base's: the files it
  generates are the variant's whole input view, by their paths in it, such
  as `sheet/A1`. It receives the base alone, not the archive's name.
- The registry lists `Gives` and `Keeps`, so every package computes the same
  variants without running anything.
- A package that registers the corpus type registers each flaw its
  perturbations give or keep. Without one, the package's run fails before any
  case runs, naming the flaw.
- A perturbation can fail on a base: its jenny errs or panics, or makes a view
  equal to the base's, or one that no archive or file tree can store, or its
  probe panics, or declines without a reason, or with one a `declined`
  section can't store. The variant then fails in every run of the package
  that owns the perturbation, naming the failure, and no case runs on it.
  Every other package skips the variant, saying that the owner reports
  why.
- `looped` makes the first cell refer to itself and gives `circular`, so
  `resolve`'s test finds its error right on every `looped` variant with
  nothing written by hand. `renamed` moves every cell one row down, rewriting each reference,
  and keeps `circular` and `dangling`, so it runs over bases that state
  either; a base that states `malformed` is declined.
- Their probes decline a base only when the perturbation can't apply to it,
  which is a fact about the sheet: it has no cells; for `looped`, its first
  cell already refers to itself; for `renamed`, a cell or a reference is on
  the last row, with no row below. A sheet a probe can't read, or one
  with a file that isn't a cell, is malformed, and no reason to decline.
  By design, the probe leaves it to the jenny, which fails on it, and so the
  perturbation fails. No input in the sheets corpus reaches that: `parse`
  errs on such a sheet, so its base states `malformed`, and both perturbations
  decline a base that states a flaw they neither give nor keep, before
  their probes run.
- It is materialized. An update writes `perturbation/<name>/in/…` and
  `perturbation/<name>/delete`, and the owner's normal run checks them like
  goldens.
- So is a decline. Where the perturbation declines the base, the owner's
  update writes `perturbation/<name>/declined`, one line: the probe's reason
  as the probe gives it, or, where the base states flaws the
  perturbation neither gives nor keeps, `the base states <flaws>, which
  <perturbation> neither gives nor keeps`. The owner's normal run compares it
  like a golden, so a missing section fails, and so does one edited by
  hand.
- Every package's update runs the variant's cases on what the perturbation
  makes, and every normal run on the committed sections. What an update
  writes depends only on the inputs and the code, so one pass of the
  module's update settles, whichever package runs first. A known gap is
  the exception: no update writes it, but for step 4's upgrades. When a
  perturbation's change moves its output, every update of the package that
  owns its test fails on it, and so does each of that package's normal
  runs once the perturbation's owner has rewritten the inputs. Before then,
  the case reads the old inputs, and that package's run of the known gap
  passes, while the perturbation owner's normal run fails on the inputs, which
  differ from what the perturbation makes. It fails until a person deletes its
  files or removes its `gaps` line, and then the package that owns its
  test runs its update, which writes the case. Until then, that
  package's normal run still fails on it, since no other package's update
  writes it.
- The update of a package that doesn't own the perturbation, alone, after the
  perturbation changed, writes the variant's cases on what the perturbation
  makes, while its normal run reads the sections the owner has yet to
  rewrite. A case whose output on those sections differs from what the
  update wrote fails, and the failure shows how the sections differ from
  what the perturbation makes, and names the module's update.
- When the committed sections give another input view than the one the
  perturbation makes, the update may do otherwise with a case than a normal
  run: run it on another value, or skip it, stop lifting before it, or fail
  it otherwise. A normal run stages the variant on what the perturbation makes,
  as the update does, to tell, and runs the case's probe, if it has one, on
  what that reaches. Where the update does otherwise, every message about
  the case ends with what it does: that it runs the case, on another value
  than the normal run where the normal run ran it; skips it, and why;
  doesn't run it, and at which lift lifting stopped; or fails it, and how
  its probe fails, a panic among them. What follows depends on what the
  message is about:
  - the case's run, a panic or a failing test among them, a file it makes,
    or a known gap's files: to run the update, fix what it reports, and
    read the diff before committing;
  - a probe that says no with no reason, or with one an outcome can't
    store, and, from step 8 on, the case's outcome: what the update writes
    for the case. That is its run's, if anything, where it runs the case;
    from step 8 on, the outcome it writes where it skips it or lifting stops
    before it; and where its probe fails, `panicked`, with the panic in
    `error.txt`, for a probe that panics, and nothing for one that says no
    with no reason, or with one an outcome can't store. On the outcome, it
    adds that the probe needs fixing;
  - a file the case commits and doesn't produce: where the update runs the
    case, to delete nothing by hand before it has run, since its run may
    still write the file; where it skips it or lifting stops before it, to
    fix the probe, or the lift or the perturbation's jenny, or to delete the
    section by hand, which the update leaves in place; where its probe
    fails, to fix the probe;
  - a `gaps` line on a case that runs nothing: where the update skips it or
    lifting stops before it, to remove the line, or fix the probe, or the
    lift or the perturbation's jenny; otherwise, to run the update, fix what it
    reports, and read the diff before committing.

  Only where the update does with the case what the normal run does is a
  message's advice its own. Sections that give the same input view, as a
  `delete` line naming a path the base lacks does, run every case on the
  same value in both runs.
- An update replaces a perturbation's `in/…`, `delete` and `declined` whole: a
  file the perturbation no longer produces is removed, and the removal shows
  in the diff.
- When a perturbation no longer applies to a base, no case runs on its
  variant. Its owner's normal run fails on any `in/…` and `delete` the
  archive still has for it, whether or not they make an input view, and
  its update replaces them with `declined`. What remains under
  `perturbation/<name>/out/` is each test's orphan.
- When a perturbation applies again to a base it declined, its owner's normal
  run fails on the `declined` section, and its update replaces the section
  with the variant's `in/…` and `delete`.
- A perturbation nobody registers any more leaves sections nothing claims. The
  root-package check reports them, and names `hypercase strip --root <dir>
  --perturbation <name>`, then the update, as it does for a removed suite
  (step 5).
- The root-package check fails on a perturbation that a package with tests
  lists in a corpus type and no package owns (step 5's rule for packages
  with no tests), and on one that two own.
- The package that owns a perturbation writes its `in/…` and `delete`, or
  its `declined`, and judges them against what the perturbation makes, or
  against why it declines the base. When the perturbation makes the variant,
  every package's normal run fails it if its committed `in/…` and
  `delete` make no input view, such as an empty `delete` or one that lists
  a path twice, and runs none of its cases. Each test's owner writes and
  judges that test's cases on the variant.

**Known gaps in a perturbation's variant.** A known gap in a case of a
perturbation's variant is a line in the base's `gaps` section that names the
perturbation. Its format (proposed) is `perturbation/<name>`, one space, the
test's name, one space, then the text. In `negative`, whose `renamed`
variant moves the negative number to A2 and errs the same wrong way as the
base, the last two lines mark that variant's `parse` and `calc` cases.
Its `looped` variant replaces the number with a cycle, on which `resolve`
and `calc` err, as their tests find right, so no line marks it. The base's
`in/…` and `gaps`, its `calc` and `parse` cases, and the perturbations'
variants:

<!-- sections: walkthrough/sheets/step07/testdata/sheet/negative.txtar in/ gaps out/calc/ out/parse/ perturbation/ -->
```
-- in/sheet/A1 --
-3
-- gaps --
parse A negative number is valid, and evaluates to itself. Waits on sheets#3.
calc A negative number is valid, and evaluates to itself. Waits on sheets#3.
variant/* parse A negative number is valid, and evaluates to itself. Waits on sheets#3.
variant/* calc A negative number is valid, and evaluates to itself. Waits on sheets#3.
perturbation/renamed parse A negative number is valid, and evaluates to itself. Waits on sheets#3.
perturbation/renamed calc A negative number is valid, and evaluates to itself. Waits on sheets#3.
-- out/calc/error.txt --
A1: unexpected "-"
  sheet/A1:1: -3
-- out/calc/failure --
calc failed: A1: unexpected "-"
-- out/calc/inputs --
error.txt
  in/sheet/A1:1-1
-- out/calc/outcome --
failed
reads circular dangling malformed
-- out/parse/error.txt --
A1: unexpected "-"
  sheet/A1:1: -3
-- out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- out/parse/inputs --
error.txt
  in/sheet/A1:1-1
-- out/parse/outcome --
failed
reads malformed
-- perturbation/looped/in/sheet/A1 --
=A1
-- perturbation/looped/out/calc/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
-- perturbation/looped/out/calc/inputs --
error.txt
  perturbation/looped/in/sheet/A1:1-1
-- perturbation/looped/out/calc/outcome --
passed
reads circular dangling malformed
-- perturbation/looped/out/evaluate/outcome --
stopped resolve
-- perturbation/looped/out/format/formulas.txt --
A1 =A1
-- perturbation/looped/out/format/inputs --
formulas.txt
  perturbation/looped/in/sheet/A1
-- perturbation/looped/out/format/outcome --
passed
-- perturbation/looped/out/parse/inputs --
-- perturbation/looped/out/parse/outcome --
passed
reads malformed
-- perturbation/looped/out/resolve/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
-- perturbation/looped/out/resolve/inputs --
error.txt
  perturbation/looped/in/sheet/A1:1-1
-- perturbation/looped/out/resolve/outcome --
passed
reads circular dangling
-- perturbation/renamed/in/sheet/A2 --
-3
-- perturbation/renamed/delete --
sheet/A1
-- perturbation/renamed/out/calc/error.txt --
A2: unexpected "-"
  sheet/A2:1: -3
-- perturbation/renamed/out/calc/failure --
calc failed: A2: unexpected "-"
-- perturbation/renamed/out/calc/inputs --
error.txt
  perturbation/renamed/in/sheet/A2:1-1
-- perturbation/renamed/out/calc/outcome --
failed
reads circular dangling malformed
-- perturbation/renamed/out/evaluate/outcome --
stopped parse
-- perturbation/renamed/out/format/outcome --
stopped parse
-- perturbation/renamed/out/parse/error.txt --
A2: unexpected "-"
  sheet/A2:1: -3
-- perturbation/renamed/out/parse/failure --
can't parse the sheet: A2: unexpected "-"
-- perturbation/renamed/out/parse/inputs --
error.txt
  perturbation/renamed/in/sheet/A2:1-1
-- perturbation/renamed/out/parse/outcome --
failed
reads malformed
-- perturbation/renamed/out/resolve/outcome --
stopped parse
```

**Known gaps the hand-written variants share.** A gap that the base's
hand-written variants share, each failing as the base fails, is one line in
the base's `gaps` section per test. Its format (proposed) is `variant/*`,
one space, the test's name, one space, then the text.

- It marks each hand-written variant's case of the test whose `failure` is
  the base's case's `failure`, byte for byte, unless the variant's own
  `gaps` mark the case. A case it marks is a known gap, as any marked case
  is (step 4).
- It needs the base's own line for the test, and the run fails without
  one. Two `variant/*` lines for one test fail the run, as do a
  `variant/*` line in a variant's `gaps` and a line that starts with any
  other `variant/…`.
- A variant's case that passes isn't marked, and passes. One that fails
  with another `failure` isn't marked, and fails, and its message shows the
  base's `failure`, which the line marks. A variant's own line for the test
  marks its case, whatever the case's `failure`. A case with no `failure`,
  as one whose test panicked without failing, isn't marked, and neither is
  one whose test panicked after it failed, though its `failure` is the
  base's.
- A variant's case whose test didn't run, since lifting stopped before it
  or its probe skipped it, failed or panicked, is marked by its committed
  files and the base's, as what reads the archive without running its
  tests marks it (below). The run fails such a marked case, as it fails
  any line that marks a case whose test didn't run (step 6), and keeps its
  files.
- The run compares what the variant's test said with what the base's said
  in the same run. Where the base's test didn't run, as where a `-run`
  leaves its case out, lifting stopped before it, or its probe said no or
  panicked, the base's committed `failure` stands in. So a `-run` marks
  what the whole run marks, unless the base's committed files differ from
  its run, which the whole run fails.
- A `variant/*` line that marks no case fails the run, in every run,
  updates included, as a closed gap does. A run judges the line only where
  it runs every hand-written variant's case of the test, which a `-run` can
  leave out. Removing the line unmarks every variant's case at once.
- When the base's case passes, the base's own line is closed (step 4), and
  the `variant/*` line marks no variant's case whose test ran, since the
  base's run gave no `failure` to match. A variant's case that still fails
  then fails unmarked, unless its own line marks it, though what reads the
  committed files (below) shows it marked while the closed line keeps the
  base's committed `failure`. One whose test didn't run stays marked by
  the committed files, as above, and fails as a marked case that ran
  nothing. Where every variant's case ran, the `variant/*` line marks no
  case, and the run fails both lines until a person removes them.
- It marks no case of a perturbation's variant. A perturbation makes at
  most one variant of a base, so its line (above) is one per test already,
  and `variant/` names the hand-written variants alone.
- What reads the archive without running its tests, such as `hypercase
  strip`, the root-package check and step 8's checks, reads the line from
  the committed files: it marks a variant's case whose committed `failure`
  is the base's committed `failure`, and whose committed `outcome` isn't
  `panicked`. The report (step 9) and the view show such a case's known
  gap as the base's `variant/*` line's.
- A gap that moves between a variant's own line and the base's `variant/*`
  line, with the same text, is the same gap: the report and the view count
  no change to the case.

In `negative`, the third and fourth lines of the base's `gaps` above mark
`parse`'s and `calc`'s cases of two hand-written variants, which keep the
negative number in A1 and add cells around it. `doubled`'s `B1` refers to
it, and `summed` adds a number and a formula, and both fail as the base
does, on A1. Their `failure` files, and the base's, are:

<!-- sections: walkthrough/sheets/step07/testdata/sheet/negative.txtar out/calc/failure out/parse/failure variant/doubled/about variant/doubled/in/ variant/doubled/out/calc/failure variant/doubled/out/parse/failure variant/summed/about variant/summed/in/ variant/summed/out/calc/failure variant/summed/out/parse/failure -->
```
-- out/calc/failure --
calc failed: A1: unexpected "-"
-- out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/doubled/about --
B1 is twice A1, so a formula refers to the negative number.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/calc/failure --
calc failed: A1: unexpected "-"
-- variant/doubled/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/summed/about --
C1 adds A1 to B1, which is 4.
-- variant/summed/in/sheet/B1 --
4
-- variant/summed/in/sheet/C1 --
=A1+B1
-- variant/summed/out/calc/failure --
calc failed: A1: unexpected "-"
-- variant/summed/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
```

**Section order, whole.**

1. The base: its hand-written sections, in the order written; then its
   update-written sections, `via/…` then `out/…`, each sorted by name.
2. Each hand-written variant, in the order written: its hand-written
   sections, then its update-written sections, sorted the same way.
3. Each perturbation's variant, by perturbation name: its inputs (`in/…`, then
   `delete`), then `declined`, then `via/…`, then `out/…`, each sorted by
   name.

| Hand-written, never touched by an update | Update-written |
|---|---|
| the comment, `in/**`, `flaws`, `properties`, `gaps` | `out/**`, `via/**` |
| `variant/<name>/`: `about`, `in/**`, `delete`, `flaws`, `properties`, `gaps` | `variant/<name>/`: `out/**`, `via/**` |
| | everything under `perturbation/<name>/` |

**Descriptions.** Each perturbation, and each hand-written variant's
`variant/<name>/about`, carries a description, under step 3's rule. A
perturbation's description is its variant's.

**Beside a property-based tester.** A perturbation resembles a generator in a
property-based tester, and what such a tester calls a property, a claim
checked over many inputs, is what this doc calls a hypothesis (step 12). This
doc's property is the fact about an input that a hypothesis classifies
inputs by. The resemblance is in structure, not
volume: a perturbation is deterministic and makes one committed variant per
base, where such a tester runs thousands of throwaway inputs and shrinks the
ones that fail. For volume, run one beside the matrix and commit what it
finds as an archive. A seeded perturbation that yields several variants is a
possible later expansion.

### What can now be seen

- A variant's point, as its overlay and its `about`: `variant/cycle` is
  `twice` with `B1` referring back to `A1`.
- One mechanical change across a corpus. Every sheet that `looped` doesn't
  decline gains a `looped` variant, with a case in every test, and on each
  `resolve` errs, as its test finds right, with nothing written by hand.
- Why a perturbation declines a base, in the base's archive: `last-row-ref`'s
  reference is on the last row, so `renamed` has no row to move it to.
- What a perturbation claims, checked. Had `renamed` broken a base's cycle,
  `resolve`'s test would fail on its variant, which states `circular`, as
  one that resolved a circular sheet.
- One gap many variants share, as one line per test. `negative`'s
  `variant/*` lines mark `doubled`'s and `summed`'s `parse` and `calc`
  cases, each failing on A1 as the base does, and a variant whose case
  fails otherwise fails unmarked.

**A variant, a perturbation, or an archive** (proposed): a variant when the
input is a base with a file or two changed and the change is what the input
is about, which its `about` says; a perturbation when one mechanical change
makes a useful input from most bases of a type, so its variant earns a case
in every test; a new archive when no base is close. A perturbation that most bases
decline is better written as variants by hand. Trade-off: a perturbation gives
breadth with no hand work, at the cost of variants a reviewer sees only in
the committed sections, not where they are written.

## 8. Outcomes

### What step 7 leaves

A case passes or fails on its files and its test, and only a known gap's
`failure` commits any of the test's verdict. Nothing records which
flaws a test read, which codes an error has, that a case was skipped,
or at which lift lifting stopped before it, and nothing asserts anything
across cases.

### What the author writes

The framework writes each case's **outcome**, the test's verdict on it. The
author may supply `Codes`, which finds an error's codes, and give a suite a
**classifier**, which refines its outcomes.

Proposed names: `decl.Project`'s `Codes` field; `hypercase.Classifier` with
its `Name`, `Description` and `Classify` fields, set as a suite's
`Classifier`; and `hypercase.Result`, what a case's run produced and the
test's verdict, which a classifier reads.

`walkthrough/sheets/step08/sheetcorpus/project.go` gives the project its
`Codes`:

<!-- source: walkthrough/sheets/step08/sheetcorpus/project.go#project -->
```go
var Project = decl.Project{
	UpdateVar:   "SHEETS_UPDATE_GOLDEN",
	RenderError: renderError,
	Positions:   positions,
	Codes: func(err error) []string {
		var e *sheet.Error
		if errors.As(err, &e) {
			return []string{e.Code}
		}
		return nil
	},
}
```

`walkthrough/sheets/step08/corpus_test.go` gives `evaluate` a classifier,
and owns the corpus check `codes` (below):

<!-- source: walkthrough/sheets/step08/corpus_test.go#evaluate -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step08"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetType,
		hypercase.Own(sheetcorpus.Parse, sheetcorpus.Resolve, evaluate),
		hypercase.Own(sheetcorpus.Looped, sheetcorpus.Renamed),
		hypercase.Own(codes),
	)
}

var evaluate = hypercase.Suite[*sheet.Graph]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
	},
	Run: func(t *hypercase.T, g *sheet.Graph) {
		t.WriteFile("values.txt", g.Evaluate().Format())
	},
	Classifier: hypercase.Classifier[*sheet.Graph]{
		Name:        "div-zero",
		Description: "Adds div-zero when some cell divides by zero.",
		Classify: func(g *sheet.Graph, got hypercase.Result) (string, error) {
			if bytes.Contains(got.File("values.txt"), []byte("#DIV/0!")) {
				return "div-zero", nil
			}
			return "", nil
		},
	},
}
```

### How the files change

Every case has an `outcome` file, skipped and stopped cases included. The
archives shown in steps 3 to 7 have them too: they come from their examples,
which today's updates write. Their projects supply no `Codes`, so no outcome
of theirs has a `codes` line.

`testdata/sheet/divide.txtar`, whose `A1` is `=B1/C1` with `C1` at `0`. The
classifier makes `evaluate`'s outcome `passed div-zero`, on the base and on
its `renamed` variant, and each case of its `looped` variant whose test
wrote the cycle's error carries its code, `codes S201`:

<!-- source: walkthrough/sheets/step08/testdata/sheet/divide.txtar -->
```
A1 divides B1 by C1, which is zero.
-- in/sheet/A1 --
=B1/C1
-- in/sheet/B1 --
1
-- in/sheet/C1 --
0
-- out/calc/inputs --
stderr.txt
  all inputs
stdout.txt
  all inputs
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/calc/stderr.txt --
A1: divides by zero
-- out/calc/stdout.txt --
#DIV/0!,1,0
-- out/evaluate/inputs --
values.txt
  in/sheet/A1
  in/sheet/B1
  in/sheet/C1
-- out/evaluate/outcome --
passed div-zero
-- out/evaluate/values.txt --
A1 #DIV/0!
B1 1
C1 0
-- out/format/formulas.txt --
A1 =B1 / C1
-- out/format/inputs --
formulas.txt
  in/sheet/A1
-- out/format/outcome --
passed
-- out/parse/inputs --
-- out/parse/outcome --
passed
reads malformed
-- out/resolve/inputs --
-- out/resolve/outcome --
passed
reads circular dangling
-- perturbation/looped/in/sheet/A1 --
=A1
-- perturbation/looped/out/calc/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
-- perturbation/looped/out/calc/inputs --
error.txt
  perturbation/looped/in/sheet/A1:1-1
-- perturbation/looped/out/calc/outcome --
passed
codes S201
reads circular dangling malformed
-- perturbation/looped/out/evaluate/outcome --
stopped resolve
-- perturbation/looped/out/format/formulas.txt --
A1 =A1
-- perturbation/looped/out/format/inputs --
formulas.txt
  perturbation/looped/in/sheet/A1
-- perturbation/looped/out/format/outcome --
passed
-- perturbation/looped/out/parse/inputs --
-- perturbation/looped/out/parse/outcome --
passed
reads malformed
-- perturbation/looped/out/resolve/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
-- perturbation/looped/out/resolve/inputs --
error.txt
  perturbation/looped/in/sheet/A1:1-1
-- perturbation/looped/out/resolve/outcome --
passed
codes S201
reads circular dangling
-- perturbation/renamed/in/sheet/A2 --
=B2/C2
-- perturbation/renamed/in/sheet/B2 --
1
-- perturbation/renamed/in/sheet/C2 --
0
-- perturbation/renamed/delete --
sheet/A1
sheet/B1
sheet/C1
-- perturbation/renamed/out/calc/inputs --
stderr.txt
  all inputs
stdout.txt
  all inputs
-- perturbation/renamed/out/calc/outcome --
passed
reads circular dangling malformed
-- perturbation/renamed/out/calc/stderr.txt --
A2: divides by zero
-- perturbation/renamed/out/calc/stdout.txt --
,,
#DIV/0!,1,0
-- perturbation/renamed/out/evaluate/inputs --
values.txt
  perturbation/renamed/in/sheet/A2
  perturbation/renamed/in/sheet/B2
  perturbation/renamed/in/sheet/C2
-- perturbation/renamed/out/evaluate/outcome --
passed div-zero
-- perturbation/renamed/out/evaluate/values.txt --
A2 #DIV/0!
B2 1
C2 0
-- perturbation/renamed/out/format/formulas.txt --
A2 =B2 / C2
-- perturbation/renamed/out/format/inputs --
formulas.txt
  perturbation/renamed/in/sheet/A2
-- perturbation/renamed/out/format/outcome --
passed
-- perturbation/renamed/out/parse/inputs --
-- perturbation/renamed/out/parse/outcome --
passed
reads malformed
-- perturbation/renamed/out/resolve/inputs --
-- perturbation/renamed/out/resolve/outcome --
passed
reads circular dangling
```

A sheet with no formulas has `format`'s outcome `skipped no formulas`, as
step 5's `negative` shows. From step 6 it needs to parse as well, since
`format` reads `parse`'s product: step 6's `negative` has `stopped parse`
there.

`Codes` adds a `codes` line to the outcome of every case whose error it
gives a code, known gaps included; a case whose error it gives none has no
such line. In archives that already carry outcomes, as step 7's do, the
committed outcome of `negative`'s eight known gaps has no `codes` line, and
their run now gives `codes S101`. So they fail, and no update writes them. A
person deletes those eight `outcome` files, and the next update adds them, as
step 4's upgrade does for a known gap whose other files match its run.

`hypercase.json` records each suite's classifier, whether the project
supplies `Codes`, and the package's corpus checks: step 5's shows them unset
and lists no check, and the registry of step 8's root package sets both and
lists `codes`.

### Rules

**The outcome.**

- Each case has an `outcome` file in its test's directory:
  `out/<test>/outcome`, and the same under a variant's prefix. The
  framework writes it and compares it byte for byte. A case that can't
  have one fails, as below.
- It is the test's verdict: `passed`, `failed`, `panicked`,
  `stopped <lift>` or `skipped <why>`. The first word is the state, and the
  rest of the line is detail. A `codes` line follows where the case has an
  error with codes, and a `reads` line where its test read flaws.
- Whether the code erred is no part of the verdict: it shows as the
  presence of `error.txt`. A case may pass with one, as `loop`'s `evaluate`
  does at step 4, and fail with none, as it does after the change that
  closes step 4.
- The project may supply `Codes func(err error) []string`, which gives an
  error its codes. Without it, no outcome has a `codes` line.
- An optional suite classifier, with a name and a description, refines the
  outcome: `passed div-zero`. It reads the verdict, `Result.Failed`, the
  error the test wrote, `Result.Err`, and the case's files, through
  `Result.File`. It can't change the state, and runs only on cases whose
  test ran and returned, passed or failed. An error or a panic in a
  classifier fails the case, and the update then writes nothing for that
  case: an update is atomic per case.
- A `failed` or `panicked` outcome is committed only on a case a `gaps`
  line marks (step 4). An update writes nothing for any other case whose
  test fails or panics.
- Skipped and stopped cases write an outcome, and their other committed
  files are orphans, but for a `failure` file, which the update removes. A
  known gap keeps the files it has, outcome included: its `gaps` line
  fails it already.
- A test that misuses `T` gives its case no outcome, and so does a lift
  that ends its run through `FailNow`, as `t.Fatal` does, or returns neither
  a product nor an error: the test gave no verdict. The case fails, and an
  update writes nothing for it. What the test failed with, if it failed, is
  reported beside the reason. Such a lift has no product, so lifting stops
  there, and the cases past it are `stopped`.
- A case with no outcome fails whether or not a `gaps` line marks it: the
  line marks the test's verdict as known to be wrong, and such a case has
  none. That applies to the cases above, and to a case whose classifier or
  `Codes` fails, or whose code, reason or detail an outcome can't store
  (below).
- A known gap's `outcome` is one of its files. A case a line marked
  before this step has none: a normal run fails on the missing file and
  says to run the update, and the update adds it when the case's other
  files match the run. A case whose files differ gains nothing and fails
  as before, and so does one whose run fails in a way that keeps an update
  from writing a case, such as an output no declaration matches. That
  upgrade, of `outcome` here and `inputs` at step 11, is the one write an
  update makes to a known gap, and it never changes or removes a file the
  case has.
- Between two revisions, a case moves on two axes: outcome and bytes.

**The `outcome` format** (proposed).

- Each line ends with a newline. The first is the state, then the detail,
  if any, after a space:
  - `passed` or `failed`, then the classifier's detail, if any;
  - `stopped`, then the lift where lifting stopped: the first lift on the
    test's path with no product, whether or not it is the lift whose
    product the test consumes;
  - `skipped`, then the probe's reason;
  - `panicked`, alone.
- Then, where a passed or a failed case has an error that `Codes` gives
  codes, the error a suite's test wrote or a lift's `Run` returned, `codes`
  and those codes, sorted byte by byte, each once, each after a space.
- Then `reads` and the flaws the test read, by name, sorted byte by
  byte, each once, each after a space, where it read any. A stopped or a
  skipped case ran nothing, and has none.
- A code has no space, semicolon, carriage return or newline. A reason or a
  classifier's detail is one line, not empty, with no space at either end,
  and has no semicolon, which joins an outcome's lines when a report shows
  it on one.
  A case whose code, reason or detail breaks this fails, naming it, and an
  update writes nothing for that case.

**Descriptions.** Classifiers carry a description, under step 3's rule.

### Corpus checks

A **corpus check** (proposed) is an assertion about a group of cases, read
from their committed files. Proposed names: `hypercase.Check`, with its
`Name`, `Description` and `Run` fields, and `hypercase.Case`, a case as a
check sees it.

Corpus checks are shown here, beside the outcomes they read. Step 12's
hypotheses, the other assertions about groups of cases, are evaluated as
corpus checks.

`walkthrough/sheets/step08/corpus_test.go` declares `codes`, which its
`init` gives to `Own`:

<!-- source: walkthrough/sheets/step08/corpus_test.go#codes -->
```go
var codes = hypercase.Check{
	Name:        "codes",
	Description: "Every code the formula evaluator defines is the code of some case's error.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		seen := map[string]bool{}
		for _, c := range cases {
			for _, code := range c.Outcome.Codes { // empty unless the case's test wrote an error
				seen[code] = true
			}
		}
		var found, missing []string
		for _, code := range sheet.Codes {
			if seen[code] {
				found = append(found, code)
			} else {
				missing = append(missing, code)
			}
		}
		if len(missing) > 0 {
			return nil, fmt.Errorf("no case's error has %s", strings.Join(missing, ", "))
		}
		return found, nil
	},
}
```

The check's findings, `testdata/checks/codes.txt`:

<!-- source: walkthrough/sheets/step08/testdata/checks/codes.txt -->
```
S101
S201
S202
```

- A corpus check has a name, a description and a `Run` over every case, and
  is registered when its package is initialized, given to `Register` or to
  `Own`. The package that registers it owns it, and its registry lists it
  under `checks`, by its name, with its description. A test function runs
  it: `hypercase.Test` runs each as the subtest `checks/<name>`
  (proposed).
- A case, as a check sees it, exposes its committed outcome, its committed
  sections, its test's registry entry, its input's stated flaws and
  its known gap. `hypercase.Case` has (proposed) `Type`, `Archive`,
  `Input`, which names the input within the archive, and `Test`, the
  test's name; `Outcome`, with its `State`, `Detail`, `Codes` and `Reads`;
  `Entry`; `Path`, the lifts the test's input passes through from the
  input's corpus type, nearest the test first, as its `paths` in the
  registry give them; `Flaws`; `Files`, the case's committed files
  under its `out/<test>/`; and `Gap`, the text of the `gaps` line that
  marks the case, or empty when none does. A perturbation's variant's `Gap`
  is read from the base's `gaps`, from the line that starts
  `perturbation/<name>`. A hand-written variant's is its own line's, or,
  where none marks the case, the base's `variant/*` line's for the test,
  where the case's committed `failure` is the base's (step 7).
- A case's `Path` is read from the registry of the package that owns its
  test, as its `Entry` is, so a check sees the path of another package's
  cases too, through the lifts that package uses, and plans none itself.
  Each lift on the path has a case of the same input, the one the case is
  built through, where the root-package check passes: a package that uses
  a lift reaches it by the path its owner records (step 6). A rule over
  what a case is built on reads those cases: a check that excuses a case a
  `gaps` line marks can also excuse each case built through a lift's case
  a line marks, since the cases past it are still built on the lift's
  product.
- A check sees every case, known gaps included: the framework exempts
  none, and each check decides. One that states a requirement over cases
  can excuse a case with a `Gap`, so that a known gap and the requirement
  coexist: it passes while every case that violates it is a known gap,
  and fails once a line is removed. One that counts what the corpus
  reaches, such as `codes`, counts known gaps too.
- A check reads only committed files, and never runs a suite, a lift or a
  perturbation. An archive that can't be read fails every check of the
  package, and an update writes no findings. So does a perturbation's variant
  whose flaws can't be known: one no corpus type lists, or one its
  perturbation declines for the flaws the base states, unless the
  archive records the decline (below). So does a registry that lists a
  suite or a lift name twice, or doesn't give each test, a lift the
  package uses included, one path from each corpus it runs over, each
  corpus once and in their order, or whose path names the test itself,
  a lift the registry doesn't list or one lift twice, or names a lift for
  a suite over the raw input view. So does one whose `"inputs"`, for an
  output or a product file, names no statement of `Inputs`, or one
  registration refuses there (step 11), and one that lists a corpus check
  twice, or gives no list of them. The root-package check fails on such a
  registry too. Where the
  package has a `_test.go` file, both say to run the update, which writes
  its registry; where it has none, both say to delete the registry, which
  no update writes.
- An archive records a perturbation's decline when it has the variant's
  `declined` section and none of its `in/…` or `delete`. Such a variant
  has no cases.
- A check reads the cases as they are committed when it runs. The module's
  update runs packages at once, so a check can run before another package
  writes its cases: its findings can take a second update to settle, and a
  normal run between the two fails on them.
- Its findings are committed as a golden at `<pkg>/testdata/checks/<name>.txt`
  in the package that owns the check. A file under `testdata/checks/` that
  is no registered check's findings fails a normal run, and an update
  leaves it in place.
- The findings format (proposed): one finding per line, each ending with a
  newline, sorted byte by byte, each once. An empty list is an empty file. A
  finding that is empty or contains a newline fails the check, and an update
  writes no findings.
- An error from `Run` is a violated requirement: it fails every run, updates
  included, and an update writes no findings.
- Corpus checks carry a description, under step 3's rule.
- It is the first assertion about a group of cases.

### What can now be seen

- The test's verdict on every case, as a file: `divide`'s `looped` variant
  is `stopped resolve` in `evaluate`, and `passed`, with `codes S201`, in
  `resolve`.
- A change moves a case on two axes. An outcome that changes is a different
  verdict; bytes that change under one outcome are a different rendering of
  the same verdict.
- A requirement over many cases: if no case's error has `S202` any more,
  the `codes` check fails.

## 9. The report

### What step 8 leaves

Every case's verdict is a file, spread over the archives. A change that
moves fifty cases is fifty sections in a diff, in path order, with the cases
whose verdict changed mixed among those whose bytes did.

### What the author writes

A person runs `hypercase report`. The project supplies the patterns that
link a known gap's text to the issue it waits on.

The command takes the flags `--root` and `--format`, and with
`--format markdown`, `--view-url` and `--max-bytes`. The patterns are
`decl.Project`'s `IssueLinks` field, a list of `decl.IssueLink`, each a
regular expression and a URL template.

`walkthrough/sheets/step09/sheetcorpus/project.go` gives the project its
`IssueLinks`, for the tracker that `negative`'s `gaps` lines name:

<!-- source: walkthrough/sheets/step09/sheetcorpus/project.go#project -->
```go
var Project = decl.Project{
	UpdateVar:   "SHEETS_UPDATE_GOLDEN",
	RenderError: renderError,
	Positions:   positions,
	Codes: func(err error) []string {
		var e *sheet.Error
		if errors.As(err, &e) {
			return []string{e.Code}
		}
		return nil
	},
	IssueLinks: []decl.IssueLink{
		{Pattern: `sheets#(\d+)`, URL: "https://example.com/sheets/issues/$1"},
	},
}
```

On a branch, in the directory of a package whose registry records the
corpus root:

```sh
hypercase report "$(git merge-base main HEAD)" HEAD > report.html
hypercase report --format text "$(git merge-base main HEAD)" HEAD
```

### How the files change

No archive changes. `hypercase.json` gains the link patterns. The report is
for the person to read, and a project needn't commit it.

`walkthrough/sheets/step09/report_test.go` runs both commands as a person
does on a branch. In a scratch repository, it runs the update on the toy at
step 9 and commits it on `main`, makes a change on a branch, runs the update
again, commits again, and runs the report in `step09/`. Its commits contain
what the report reads: `go.mod`, the registries and the archives, and the
corpus check's findings, which step 11 adds to the report. The change makes
three edits:

- `calc` gains a classifier, `warned`, which adds `warned` to the outcome
  of each case where calc writes a warning.
- The archive `blank` is renamed `empty`.
- The sheet package words a file that is not a cell as
  `notes: not the name of a cell`, where it said `notes: not a cell name`.

The example commits what the report writes as its test's goldens, so that
the walkthrough can show it: the plain text, below, and the page,
`walkthrough/sheets/step09/testdata/report.html`, too long to show here,
which a browser opens as it is.

The report reads each archive as each revision commits it.
`testdata/sheet/notes.txtar` has two of the cases the sample below
reports. At `<a>`:

<!-- source: walkthrough/sheets/step09/testdata/sheet/notes.txtar -->
```
A note kept beside the cells, in a file that is not a cell.
-- in/sheet/A1 --
1
-- in/sheet/notes --
remember the milk
-- flaws --
malformed
-- out/calc/error.txt --
notes: not a cell name
  sheet/notes
-- out/calc/inputs --
error.txt
  in/sheet/notes
-- out/calc/outcome --
passed
codes S101
reads circular dangling malformed
-- out/evaluate/outcome --
stopped parse
-- out/format/outcome --
stopped parse
-- out/parse/error.txt --
notes: not a cell name
  sheet/notes
-- out/parse/inputs --
error.txt
  in/sheet/notes
-- out/parse/outcome --
passed
codes S101
reads malformed
-- out/resolve/outcome --
stopped parse
-- perturbation/looped/declined --
the base states malformed, which looped neither gives nor keeps
-- perturbation/renamed/declined --
the base states malformed, which renamed neither gives nor keeps
```

and at `<b>`, each `error.txt` starts `notes: not the name of a cell`, under
the same outcome.

### Rules

- `hypercase report <a> <b>`, from `cmd/hypercase`, takes two git revisions,
  reads both from the repository's object store, never the working tree,
  and writes one HTML page on stdout. It exits 0 when it writes the report,
  2 for a usage error, and 1, with the cause on stderr, when it can't build
  one.
- Each argument is one revision, which must resolve to a commit. No range is
  parsed: `A..B` and `A...B` name no commit, and a caller that wants a merge
  base computes it and passes it. Flags come before the revisions: every
  argument after `--`, or after the first revision, is a revision, even one
  that starts with `-`, and none is ever read as a flag of git's.
- It reads registries and archives, and from step 11 corpus checks'
  findings, never Go source. At each revision it
  merges the registries that record the corpus root, so one module can have
  several. Only `<a>` may lack them, as a revision from before the project
  used hypercase does; every case at `<b>` then appeared. A corpus root that
  no registry records at `<b>` fails the report: the root is wrong.
- It reads each registry format from the oldest it reads to its own, and
  refuses any other at `<b>`, naming the revision, the registry and its
  format: for a newer format, saying to run the report from that revision's
  hypercase, and for an older one, giving the oldest format it reads. At
  `<a>`, a registry of the corpus root of such a format leaves the whole
  revision unread past its registries, and the report says so, giving the
  registry, its format and those it reads: it shows no change, only the
  corpus at `<b>`, and succeeds. A change that moves a project to a
  hypercase that no longer reads its base's format, or back to one that
  doesn't read it yet, gets a report, not a failure. Any other registry it
  refuses at `<a>` fails the report, as at `<b>`, and so does one of a
  newer format that names no corpus root, which may be another root's. A
  registry of an older format it reads that has what a later format added
  is refused too, and so is one the update couldn't have written, as a
  check refuses one of today's (step 8). A registry without
  a `corpusRoot` key, or with a null one, is refused, wherever it is.
- A case exists at a revision when its `outcome` file does. A changed case
  takes one of these ranks, listed in rank order, the changes to cases at
  `<a>` first: outcome changed, at both revisions; disappeared, at `<a>`
  only; bytes changed, under the same outcome, when another of its files is
  added, changed or removed; appeared, at `<b>` only. A change to an
  input's description, inputs, flaws or `gaps` lines alone ranks no case,
  and neither does a perturbation's `declined` section, which the report
  doesn't show.
- Inputs go by corpus type, then archive, then the base, the hand-written
  variants by name, and the perturbations' variants by perturbation name; an
  input's cases by test; names byte by byte. Within a rank, changes go in
  that order.
- Each input's stated flaws are shown beside it: for a perturbation's
  variant, its perturbation's `Gives`, and each of its `Keeps` that the base
  states, marked given or kept. Each `gaps` line shows on the case it marks,
  linked to its issue through the patterns the project supplies, one per
  issue tracker its `gaps` lines name, and labelled a closed gap where the
  case is closed (step 4), and a misplaced gaps line where the case ran
  nothing. A case of a hand-written variant that the base's `variant/*`
  line marks (step 7) shows the line named as the base's. A changed case
  that a line marks at `<a>`, and none at `<b>`, where its outcome says
  passed, shows `<a>`'s line as the known gap the change closed, named as
  the base's where it is.
- What the report can't show as it is, it lists as a problem at its
  revision, and doesn't pick: a test two registries claim, whose
  descriptions it shows neither of; a committed test no registry claims; a
  stated flaw no registry lists; a `gaps` line naming a test, or a
  perturbation, no registry has; a section it can't place in an input or a
  case; a case with files and no `outcome`, whose files it leaves out; a
  perturbation's variant whose perturbation no corpus type lists; a link
  pattern at `<b>` that is not a regular expression, which links nothing;
  and a `gaps` line on a case that ran nothing, which the run refuses. A `flaws`, `gaps` or `outcome` section it can't parse, and
  a section an archive has twice, each fail the report.
- hypercase's own CI runs the report over the toy on each pull request, from
  its merge base to its head, once per corpus root, and keeps the pages.
- Step 11 adds a fifth rank, ranges changed, the input lines beside each
  changed file, and corpus checks' findings.

**Flags.**

- `--root <dir>` names the corpus root, relative to the current directory
  and inside the repository; the report refuses an absolute path. Without
  it, the report takes the root that the registry of the package in the
  current directory records, at `<b>`, or at `<a>` where `<b>` has no
  module there, or, with no registry there, the module-root corpus, from
  any directory of the module.
- `--format text` writes the problems and the ranked changes as plain text
  instead of the page.
- `--format markdown` writes the report as Markdown instead, for a comment
  on a pull or merge request, which `--view-url` links to a page of the
  view and `--max-bytes` caps; `go doc ./cmd/hypercase` describes it.

**Link patterns.** Each `decl.IssueLink` is a regular expression and a URL
template, which may use the expression's groups. The report reads them from
the registries at `<b>`. Text that matches a pattern, in a `gaps` line or a
description, links to the URL it makes.

**The page.** One HTML file, which runs no script and loads nothing: its
styles are inline, and every archive's text is escaped. In order:

- the problems, at `<b>`, then at `<a>`;
- the changes, ranked, each file of a changed case with how many lines it
  adds and removes, and its line diff, folded;
- a matrix per corpus type at `<b>`: its inputs by each test that
  runs on the type's archives. Each case shows its state and detail, its
  rank if it changed, and the `gaps` line that marks it; a marked case the
  run runs and judges failed is marked a known gap, and a case the run
  fails, as a marked one whose test passed, is marked so;
- the descriptions of each corpus type, test, output declaration,
  classifier, perturbation and flaw, from `<b>`, or from `<a>` for what
  `<b>` lacks, marked as such; and of each archive and hand-written variant
  only at `<a>`, from its `about`.

An unchanged case shows only its state, so the page grows with the change.
The line diff numbers each distinct line once, so comparing two lines costs
the same whatever their length. It sets aside the lines both files start
and end with, then finds the shortest edit script by Myers' algorithm, whose
cost grows with the length of what is left times the size of its change, up
to a fixed budget for each attempt. Past that, it aligns the two on the
lines each has exactly once, in an order both share, and diffs each
stretch between them the same way. The whole diff shares one fixed budget,
which alone pays to look for such lines. Each stretch also has a fixed
amount of work for each of its lines, which it spends once the shared
budget is gone. So a short change after a long rewrite is still diffed
exactly when a line both files have once lies between them, which puts the
change in a stretch of its own. A diff's work is at most the budget plus a
fixed amount for each line, so its cost never grows with the product of
the files' lengths. A
stretch with no such line, or that the budget and its own work no longer
cover, is left unaligned: its diff is one line saying how many lines it
leaves out of each file, and its file says it is partly unaligned in place
of counts that would be wrong. The same revisions give the same bytes.

**The plain-text format.** The problems first, when there are any, as
the page gives them: under the heading `problems`, a line `at <rev>` per
revision that has them, `<b>` first, and under it one line per problem, its
place, where it has one, then what it is. Then one heading per rank that has
changes, in rank order. Under it, one line per case: its input, its test,
and its outcome, or the change in it, each outcome on one line, its lines
joined by a semicolon and a space: `passed; codes S101; reads malformed`.
So `outcome` is never listed as a file, and nor is `inputs` (step 11).
Under each case, one line per other file of the case that was added,
changed or removed. For the example's
change,
`walkthrough/sheets/step09/testdata/report.txt`:

<!-- source: walkthrough/sheets/step09/testdata/report.txt -->
```
outcome changed
  sheet/divide calc: passed; reads circular dangling malformed -> passed warned; reads circular dangling malformed
  sheet/divide/perturbation/renamed calc: passed; reads circular dangling malformed -> passed warned; reads circular dangling malformed
disappeared
  sheet/blank calc: passed; codes S101; reads circular dangling malformed
    error.txt removed
  sheet/blank evaluate: stopped parse
  sheet/blank format: stopped parse
  sheet/blank parse: passed; codes S101; reads malformed
    error.txt removed
  sheet/blank resolve: stopped parse
bytes changed
  sheet/notes calc: passed; codes S101; reads circular dangling malformed
    error.txt changed
  sheet/notes parse: passed; codes S101; reads malformed
    error.txt changed
appeared
  sheet/empty calc: passed; codes S101; reads circular dangling malformed
    error.txt added
  sheet/empty evaluate: stopped parse
  sheet/empty format: stopped parse
  sheet/empty parse: passed; codes S101; reads malformed
    error.txt added
  sheet/empty resolve: stopped parse
```

A renamed archive's cases are new cases: the report knows an input by its
name, so `blank`'s cases disappear and `empty`'s appear, with the same
files. `blank` states `malformed`, which neither perturbation gives or keeps,
so neither makes a variant of it, and only its base's cases move.

### What can now be seen

- A change ranked across the whole corpus. The changes to cases that
  existed come first: changed verdicts, then what disappeared, then what
  was only reworded. What appeared comes last.
- The matrix for each corpus type at `<b>`, each case with its state and
  known gaps marked.
- Each known gap beside its case, linked to the issue it waits on.
- The descriptions of everything the change touches, what it removed
  included.
- What the registries and archives disagree on, as problems, beside
  everything the report could place.

## 10. Chaining

### What step 9 leaves

A CSV export is a sheet in another form. To run the sheet's tests on a CSV,
a suite runs the import and everything after it. A change in the import then
fails every test downstream, and the sheet in between is recorded nowhere.

### What the author writes

A **file lift** is a lift whose product type is another corpus type. Its
product is the files it makes, which are that type's input, and they are
committed as such.

Proposed names: `hypercase.FileLift`, with its `Product` field, which
declares the product's files, and its `Run`,
`func(t *hypercase.T, in In) (jenny.Files, error)`, which returns them.
`Run` makes them with a [jenny](https://pkg.go.dev/github.com/sdboyer/jenny),
a named generator function, which here generates the product's files from
the lift's input: `import` calls `Importer.GenerateWith(t.Calls, in)`, and
`t.Calls` records each call the jenny makes. The jenny receives the input
alone, so it finds the CSV by its tree, not by the archive's name. `view`
gives each file of the sheet that `sheet.ImportCSV` returns as one of the
jenny's files.

Whether the jenny's error is right is `import`'s call, as `parse`'s is for
its own. The importer's own error, a `*sheet.Error`, is right on a CSV that
states one of the three flaws `import` reads. Any other error means the
input is no CSV export the importer can read, and `import` ends its run with
`t.Fatalf`, a fault of its case: an input that breaks the corpus type's rule
(one file, `in/csv/<name>.csv`, with a name that has a character that is
neither white space nor a format character); an input the jenny can't walk;
and a CSV it can't read. White space and format characters are Unicode's
White_Space and category Cf, so a name of a zero-width space alone breaks
the rule. `TestImportFault`, in `step10/sheetcorpus/`, runs an update on an
archive with two CSVs, and its case of `import` fails with the fault, which
quotes what `import` said:

```
import ended its run through FailNow, as t.Fatal does, so it returned no product and no error. It failed:
  can't read the export: import: the input holds ["csv/a.csv" "csv/b.csv"], and a CSV export is one file, csv/<name>.csv, with a name holding a character that is neither white space nor a format character
Fix the lift: it returns its product, or an error that says why the input has none. An update writes nothing for this case.
```

`walkthrough/sheets/step10/sheetcorpus/types.go` declares the corpus type,
the three flaws `import` reads, the jenny and the lift:

<!-- source: walkthrough/sheets/step10/sheetcorpus/types.go#import -->
```go
type CSV struct{ fs.FS } // in/csv/<name>.csv

var CSVType = decl.Type[CSV]{
	Dir:         "csv",
	Description: "A CSV export: one file, in/csv/<name>.csv, with a name holding a character that is neither white space nor a format character; one row of the sheet per record, where a quoted field may hold a newline.",
}

var Unterminated = decl.Flaw{
	Name:        "unterminated",
	Description: "Some quoted field is never closed.",
}

var StrayQuote = decl.Flaw{
	Name:        "stray-quote",
	Description: "Some unquoted field holds a quote, or some quoted field has text after its closing quote.",
}

var OutOfRange = decl.Flaw{
	Name:        "out-of-range",
	Description: "Some field that is not empty lies past the sheet's last column, XFD, or its last row, 1048576.",
}

// Importer is the jenny that makes a sheet of a CSV export.
var Importer = jenny.For[CSV]().New("import", func(in CSV) (jenny.Files, error) {
	var paths []string
	err := fs.WalkDir(in, ".", func(p string, d fs.DirEntry, err error) error {
		if err == nil && !d.IsDir() {
			paths = append(paths, p)
		}
		return err
	})
	if err != nil {
		return nil, err
	}
	var name string
	ok := len(paths) == 1 && path.Dir(paths[0]) == "csv"
	if ok {
		name, ok = strings.CutSuffix(path.Base(paths[0]), ".csv")
	}
	ok = ok && strings.ContainsFunc(name, func(r rune) bool {
		return !unicode.In(r, unicode.White_Space, unicode.Cf)
	})
	if !ok {
		return nil, fmt.Errorf("the input holds %q, and a CSV export is one file, csv/<name>.csv, with a name holding a character that is neither white space nor a format character", paths)
	}
	return view(sheet.ImportCSV(in, paths[0]))
})

var Import = hypercase.FileConverter[CSV, Sheet]{
	Name:        "import",
	Description: "Turns each CSV field into a cell: row 1, field 2 is B1.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "The line the importer can't read, and why.", Inputs: decl.FromPositions},
	},
	Product: []decl.Output{
		{Pattern: "sheet/*", Description: "One file per cell, as a sheet's in/sheet/ holds them.", Inputs: Export},
	},
	Run: func(t *hypercase.T, in CSV) (jenny.Files, error) {
		files, err := Importer.GenerateWith(t.Calls, in)
		var e *sheet.Error
		switch {
		case err != nil && !errors.As(err, &e):
			// Only the importer's own error has a code: any other means the
			// input is no CSV export the importer can read.
			t.Fatalf("can't read the export: %v", err)
		case err != nil && !t.Has(Unterminated, StrayQuote, OutOfRange):
			t.Errorf("can't import the export: %v", err)
		case err == nil && t.Has(Unterminated, StrayQuote, OutOfRange):
			t.Error("imported an export the importer can't read")
		}
		return files, err
	},
}
```

The root package registers the new type and flaws, and owns the new
lift. Its `codes` check (step 8) counts the importer's codes,
`sheet.CSVCodes`, beside the evaluator's, `sheet.Codes`.
`walkthrough/sheets/step10/corpus_test.go`:

<!-- source: walkthrough/sheets/step10/corpus_test.go#register -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step10"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.Unterminated, sheetcorpus.StrayQuote, sheetcorpus.OutOfRange,
		sheetcorpus.SheetType, sheetcorpus.CSVType,
		hypercase.Own(sheetcorpus.Import, sheetcorpus.Parse, sheetcorpus.Resolve, evaluate),
		hypercase.Own(sheetcorpus.Looped, sheetcorpus.Renamed),
		hypercase.Own(codes),
	)
}
```

Each other package whose tests read past it registers the type and adds
the lift to its `Use`. `cli/` uses `sheetcorpus.Import`, for `calc`, and
`format/` uses it beside `sheetcorpus.Parse`. Neither registers the CSV
flaws: a package that uses a lift another owns needn't register the
flaws the lift reads, which the owner's run checks:

<!-- source: walkthrough/sheets/step10/format/corpus_test.go#register -->
```go
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step10"),
		sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetType, sheetcorpus.CSVType,
		hypercase.Use(sheetcorpus.Import, sheetcorpus.Parse), // computed here; their sections are left alone
		hypercase.Own(format),
	)
}
```

### How the files change

A new corpus directory, `testdata/csv/`. Each archive whose CSV `import`
makes a sheet of has the product under `via/<lift>/`, and every archive has
the cases of `import` and of every test past it.
`testdata/csv/prices.txtar`:

<!-- source: walkthrough/sheets/step10/testdata/csv/prices.txtar -->
```
Two prices and their total, exported as CSV.
-- in/csv/prices.csv --
4,6,=A1+B1
-- via/import/sheet/A1 --
4
-- via/import/sheet/B1 --
6
-- via/import/sheet/C1 --
=A1+B1
-- out/calc/inputs --
stdout.txt
  all inputs
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/calc/stdout.txt --
4,6,10
-- out/evaluate/inputs --
values.txt
  via/import/sheet/A1
  via/import/sheet/B1
  via/import/sheet/C1
-- out/evaluate/outcome --
passed
-- out/evaluate/values.txt --
A1 4
B1 6
C1 10
-- out/format/formulas.txt --
C1 =A1 + B1
-- out/format/inputs --
formulas.txt
  via/import/sheet/C1
-- out/format/outcome --
passed
-- out/import/inputs --
via/import/sheet/A1
  in/csv/prices.csv
via/import/sheet/B1
  in/csv/prices.csv
via/import/sheet/C1
  in/csv/prices.csv
-- out/import/outcome --
passed
reads out-of-range stray-quote unterminated
-- out/parse/inputs --
-- out/parse/outcome --
passed
reads malformed
-- out/resolve/inputs --
-- out/resolve/outcome --
passed
reads circular dangling
```

`testdata/csv/open-quote.txtar`. `import`'s test passes, since the CSV
states `unterminated`, and lifting stops at `import`, before every test past
it:

<!-- source: walkthrough/sheets/step10/testdata/csv/open-quote.txtar -->
```
A quoted field that never closes.
-- in/csv/open-quote.csv --
4,"six,=A1+B1
-- flaws --
unterminated
-- out/calc/outcome --
stopped import
-- out/evaluate/outcome --
stopped import
-- out/format/outcome --
stopped import
-- out/import/error.txt --
import: line 1: quote never closes
  csv/open-quote.csv:1: 4,"six,=A1+B1
-- out/import/inputs --
error.txt
  in/csv/open-quote.csv:1-1
-- out/import/outcome --
passed
codes C101
reads out-of-range stray-quote unterminated
-- out/parse/outcome --
stopped import
-- out/resolve/outcome --
stopped import
```

A jenny's error starts with the jenny's name, so `import`'s `error.txt` starts
`import: `. The jenny's error wraps the importer's, so `Codes` reaches it,
and the outcome has its code.

`testdata/csv/stray-quote.txtar` states `stray-quote`, for a quote inside an
unquoted field, and `testdata/csv/past-xfd.txtar` states `out-of-range`, for
a field in column 16385, one past XFD. `import` errs on them with `C102` and
`C103`, and every test past it is `stopped import`, as for `open-quote`.
So each of the importer's codes is the code of some CSV's error, and the
`codes` check's findings, `testdata/checks/codes.txt`, list them beside the
evaluator's:

<!-- source: walkthrough/sheets/step10/testdata/checks/codes.txt -->
```
C101
C102
C103
S101
S201
S202
```

`testdata/csv/loop.txtar` states `circular`, which `resolve` reads past
the lift. Its `error.txt` quotes `sheet/A1` and `sheet/B1`, which only the
product has: past `import`, `RenderError` gets the product as the input
view.

<!-- source: walkthrough/sheets/step10/testdata/csv/loop.txtar -->
```
A1 and B1 refer to each other, exported as CSV.
-- in/csv/loop.csv --
=B1,=A1
-- flaws --
circular
-- via/import/sheet/A1 --
=B1
-- via/import/sheet/B1 --
=A1
-- out/calc/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/calc/inputs --
error.txt
  via/import/sheet/A1:1-1
  via/import/sheet/B1:1-1
-- out/calc/outcome --
passed
codes S201
reads circular dangling malformed
-- out/evaluate/outcome --
stopped resolve
-- out/format/formulas.txt --
A1 =B1
B1 =A1
-- out/format/inputs --
formulas.txt
  via/import/sheet/A1
  via/import/sheet/B1
-- out/format/outcome --
passed
-- out/import/inputs --
via/import/sheet/A1
  in/csv/loop.csv
via/import/sheet/B1
  in/csv/loop.csv
-- out/import/outcome --
passed
reads out-of-range stray-quote unterminated
-- out/parse/inputs --
-- out/parse/outcome --
passed
reads malformed
-- out/resolve/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/resolve/inputs --
error.txt
  via/import/sheet/A1:1-1
  via/import/sheet/B1:1-1
-- out/resolve/outcome --
passed
codes S201
reads circular dangling
```

`hypercase.json` gives every lift `"file"`, true for a file lift, and
`"productFiles"`, its product declarations, which are empty for every other
lift.

### Rules

- An upstream product is read as downstream input, within the same archive.
- A file lift's product is another corpus type's input. It is committed
  under `via/<lift>/`, which is the product only, under whatever file names
  the product has: `via/import/sheet/A1` is the downstream input's
  `sheet/A1`.
- A `hypercase.FileLift[In, Out]` declares its product's files in
  `Product`, each with a pattern and a description, as a suite declares its
  outputs, and its `Run` returns them, by their paths in the product's
  input view. A value lift gives no `Product`. A file lift's case writes its
  own files as a value lift's does (step 6), under `out/<lift>/`, and they
  are never part of its product.
- `Run` makes the files through the jenny pipeline that makes them, which
  it calls with `GenerateWith(t.Calls, in)`: `t.Calls` records each call
  the pipeline makes. A `Run` that returns a product with no call
  recorded, an empty one included, fails its case. A check of jenny's own that fails, such as two files
  whose paths are equal ignoring case, reaches `t.Calls` as a call of kind
  `jenny.Check`, and fails the case whether or not a `gaps` line marks it.
- The error `Run` returns means only that the input has no product, as a
  value lift's does, and whether erring was right is the lift's call, made
  through `t`. A jenny's error starts with the jenny's name and wraps the
  error its function returned, so `errors.As` reaches that error: `import`
  tells the importer's own error from any other, and `Codes` finds its
  code.
- Each product file sits in a tree, a top-level directory of the product's
  input view, as `sheet/A1` does; `params/` is reserved there as in every
  input view. A pattern of `Product` that can match no such file fails the
  run.
- The framework validates the product as a jenny FS does. A product file
  it refuses, one outside a tree or under `params/`, one that no
  declaration or two declarations match, and one an archive can't store
  fail the lift's case, and an update writes nothing for that case. An
  archive can't store a file with no final newline, or one whose name
  doesn't read back as written, such as a name with a newline in it or a
  space at its end.
- In an update, when anything but a `gaps` line keeps a file lift's case
  from being written, such as a check of jenny's own that fails, a product
  an archive can't store or a `RenderError` that panics, every case past the
  lift fails, runs nothing, and is not written either: a normal run reads
  what the lift's case commits. That is the owner's verdict, under its
  Project. A package that only uses the lift doesn't judge the lift's case
  with its own Project, which may differ from the owner's: it judges the
  case under a bare Project, whose `RenderError`, `Codes` and `Positions`
  (step 11) fail no case, and by its own declaration of the lift. When it
  registers the owner's declaration, it fails the cases past the lift on
  what keeps the lift's case from being written under any Project, such as
  a check of jenny's own or a product an archive can't store. The
  root-package check fails when the declarations differ in what the
  registries record, below; it can't compare two `Run`s. When the owner's
  Project alone keeps its update from writing the lift's case, as a
  `RenderError` or a `Positions` that panics on the lift's error does, the
  using package's update writes the cases past the lift, and its normal
  runs, which read the lift's committed outcome, fail them until the
  owner's update writes that case.
- The lift's own case files sit in `out/<lift>/`, like any test's. A
  lift's name covers both directories.
- A variant's product goes under `variant/<name>/via/<lift>/` or
  `perturbation/<name>/via/<lift>/`, and is the variant's whole product,
  not an overlay on the base's.
- `out/` has only terminal outputs: nothing downstream reads from it.
- The update of the package that owns the lift replaces `via/<lift>/…`
  whole, at every level: a file the lift no longer produces is removed, and
  the removal shows in the diff. A lift that has no product for the input,
  or before which lifting stops, or whose variant's perturbation declines
  the base, has no product, and the update removes its `via/<lift>/`. That
  package's normal run fails on what remains there, and says to run the
  update, unless the update runs the lift on another value, past another
  file lift, as below.
- In an update, the cases past the lift read the product it makes in that
  run, in every package. In a normal run, every package's cases past it
  read the committed `via/` files, so churn upstream fails only the
  upstream test, and only the package that owns the lift runs it, in the
  lift's own case. A downstream case reads the lift's committed `outcome`
  and `error.txt`. Where the outcome is `passed` or `failed` and there is no
  `error.txt`, the committed product is the downstream input, and a product
  with no files gives its readers an empty view. Where the outcome is
  `stopped <lift>`, the downstream case is stopped at the same lift, as the
  record has it. At an `error.txt`, at any other outcome, or with none,
  lifting stops at the file lift itself.
- A case past a file lift may run in the update on another value than in
  a normal run, since the update reruns every lift on its path, or be
  skipped, stopped or failed there otherwise. When the update runs the
  case, the case's committed files, a file lift's product among them, are
  no orphans, and what the update writes for the case, if anything, is its
  run's. A normal run of a package that owns every file lift on the
  case's path stages the input as its update does, on what a perturbation
  makes for its variant, and runs the case's probe, if it has one, on what
  that reaches. Where the update does otherwise with the case, every
  message about the case ends with what it does, as step 7 gives for a
  perturbation's variant, a panic of the case's run or its probe and a
  known gap's files among them. So does each message about the lift's
  own case, a file of its committed product included. Where a lift before
  every file lift on the case's path has no product for the input in the
  update, which then reaches none of them, the message names it, and the
  last file lift, whose outcome and product a normal run reads from the
  archive. On a perturbation's variant that the update runs on what the
  perturbation makes now, where a normal run reads the inputs the archive
  has, it names the perturbation for that instead, and no file lift.
  When the update writes nothing for the case of a lift on the case's
  path, the message says so, names the lift, and says to fix what that
  case reports, and, on a file the case commits, to delete nothing by hand
  before the update has run. Another package's normal run doesn't run the
  file lifts it doesn't own, so it can't tell what its update does with a
  case past one: every message about such a case says so, names the lift,
  says that a normal run reads the lift's outcome and product from the
  archive, and says to run the update, fix what it reports, and read the
  diff before committing, or, on a file the case commits, to delete nothing
  by hand before the update has run. The update may not reach the lift at
  all, where a lift before it has no product for the input.
- A case past a file lift that runs on a committed product the lift no
  longer makes, and no longer produces a file it commits, runs on what the
  lift makes in the update, whose run may still write the file. A normal
  run of a package that owns every file lift on the case's path tells
  whether the update runs the case on another product, and if it does,
  says to delete nothing by hand before the update has run.
- A file lift past another file lift is such a case too: in a normal run
  of the package that owns both, it runs on the earlier lift's committed
  product, and its update reruns it on what the earlier lift makes. A file
  of its committed product that its normal run doesn't make, because the
  run made another product or had none, is one the update may still make.
  The normal run says what the update does with the lift's case: if it
  runs the lift, to delete nothing by hand before it has run; if lifting
  stops before the lift, that it removes the file; if it writes nothing for
  the earlier lift's case, to fix what that case reports, and delete
  nothing by hand before the update has run.
- A file lift's known gap includes its `via/` product: no update writes
  it, and a product that differs from what the lift makes fails the case,
  in every run. An update writes the cases past it from what the lift makes
  now. So when the lift now makes a product where the committed outcome and
  `error.txt` give none, or the other way round, or both give one and the
  products differ, the cases past it fail normal runs, which read the
  committed outcome, `error.txt` and product, until a person resolves the
  known gap. Deleting the case's files includes deleting its product.
  `hypercase strip` leaves both in place, and `--gaps` strips both. It
  reads from the registries which tests are file lifts: a `via/<test>/…`
  of a test they say is none is part of no case, so strip removes it even
  when a `gaps` line marks the test's case. A test they don't name keeps
  its `via/` with its known gap, and so does one that any of them says is
  a file lift, where they disagree. The root-package check fails on each
  registry that makes them disagree: on the lift, where registries of
  packages with tests record it differently, and on a registry in a
  package with no `_test.go` file, by that registry's own failure.
- The flaws an input states apply to every test the input reaches,
  through the lift too, and each test reads those it needs. A CSV with a
  quote that never closes states `unterminated`, which `import` reads, and
  a CSV whose imported sheet has a cycle states `circular`, which `resolve`
  reads. A package that uses a lift another owns needn't register the
  flaws the lift reads: the owner's run checks them.
- One type's lift can feed another type's ladder: a `CSV`'s `import` makes a
  sheet. Paths through file lifts count toward the one path to each
  consumed type, and a test's path from `csv` in the registry, and so its
  cases' `Path` (step 8), runs through `import`: `resolve`, `parse`, then
  `import`, for `evaluate`. The `format` package, which uses `import` and
  `parse`, reaches `parse` from `csv` through `import`, as the root
  package, which owns both, does: step 6's rule for a lift a package uses.
- A suite reaches across types by the type it consumes: `calc`, which
  consumes `Sheet`, runs on every CSV that `import` makes a sheet of.
- Past a file lift, a case's input view, which `RenderError` receives, is
  that lift's product.
- The root-package check claims `via/<lift>/…` in a corpus for each file
  lift a package owns over it; any other `via/` section is unclaimed, and
  its failure names `hypercase strip --root <dir> --test <lift>`, then the
  update, as it does for a removed suite (step 5). Where the lift's name
  breaks the naming rule, as in `via/Old/…`, the failure says to delete
  the sections by hand, or to strip with no flags, as for a test of
  such a name. When a `gaps` line marks a case of those sections and the
  registries disagree on whether the lift is a file lift, whether strip
  leaves them turns on that, so the failure names no strip: it says to
  settle the registries first, then run the check again.
- The root-package check fails when the registries of packages with tests
  that own or use a lift record it differently, any lift: its
  description, input, product, `file`, outputs or `productFiles`. It fails
  once per lift, naming the packages and every field that differs. A
  registry in a package with no `_test.go` file isn't compared: no test
  runs what it records, and its own failure says to delete it. When the
  packages register one declaration already, a registry is stale, and the
  update, which rewrites the registries, ends the failure. The comparisons
  of flaws and corpus types (steps 5 and 6) say so too.
- A corpus check (step 8) receives a file lift's committed product as its
  case's `Product`, by each file's path under `via/<lift>/`.
- The report (step 9) shows a file lift's product as files of the lift's
  case, after the case's own files, each as `via/<lift>/` and its path in
  the product: `via/import/sheet/A1`, under the same name in a variant. So
  a change to the product alone ranks the lift's case bytes changed, and
  each case past the lift ranks on its own files. The lift's product
  declarations are described with its outputs, each as `via/<lift>/` and
  its pattern. A `via/<lift>/` section whose lift no registry declares as a
  file lift over its corpus is a problem, which the report leaves out, so
  it compares no product of the section's case between the revisions. A
  product with no `outcome` in its case is a problem too, as step 9's
  files with no `outcome` are, named by the case's `via/<lift>/`.
- `testdata/sheet/prices.txtar` and `testdata/csv/prices.txtar` both reach
  `evaluate`, the second through `import`. Their inputs are `sheet/prices`
  and `csv/prices` (step 3), and their cases' subtests
  `TestCorpus/sheet/prices/evaluate` and `TestCorpus/csv/prices/evaluate`.

### What can now be seen

- The sheet a CSV yields, as committed files beside the CSV. A change to the
  import shows as a change to `via/import/`, which the report ranks on
  `import`'s case, and fails `import`'s test alone until the update; the
  tests downstream read the committed sheet.
- Where a chained input stops: `open-quote`, `stray-quote` and `past-xfd`
  at `import`, with every test past it `stopped import`.
- Every code the importer defines, the code of some CSV's error: if no CSV's
  error has `C102` any more, the `codes` check fails.
- A CSV and a hand-written sheet with the same cells side by side in the
  matrix, `csv/prices` beside `sheet/prices`.

## 11. Reverse maps

### What step 10 leaves

The report shows which outputs changed, not which input lines they came
from. A reviewer reading a changed `values.txt` searches the sheet's cells by
hand, and, through a file lift, the CSV.

### What the author writes

Every output declaration says which input lines its files come from, in its
`Inputs` field. That map from an output back to its inputs is a **reverse
map**. A **range** is a span of lines in one file of the case's input view.
The steps before this one show their declarations' `Inputs` without
comment.

Adopting this step means editing every output declaration: each suite's,
`stdout.txt`, `stderr.txt` and `error.txt` included, each lift's `Outputs`,
and each file lift's `Product`. Each states one of these (proposed names):

- a `decl.InputsFunc`, a function that maps one output file to its ranges;
- `decl.AllInputs`, which says each file depends on the whole input view;
- `decl.FromPositions`, on a declaration whose pattern is exactly
  `error.txt`, which takes the error's ranges from the project's
  `Positions`.

`walkthrough/sheets/step11/sheetcorpus/inputs.go` has the toy's maps, and
the `Positions` its `Project` sets, `Positions: positions`:

<!-- source: walkthrough/sheets/step11/sheetcorpus/inputs.go -->
```go
// walkthrough/sheets/step11/sheetcorpus/inputs.go
package sheetcorpus

import (
	"fmt"
	"io/fs"
	"strings"

	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

// Cells maps an output file to every cell of the sheet, whole: a cell's
// value depends on the cells its formula refers to, and theirs on others.
var Cells = decl.InputsFunc(func(in fs.FS, _ string) ([]decl.Range, error) {
	cells, err := fs.Glob(in, "sheet/*")
	if err != nil {
		return nil, err
	}
	rs := make([]decl.Range, len(cells))
	for i, c := range cells {
		rs[i] = decl.Range{Path: c} // 0, 0: the whole file
	}
	return rs, nil
})

// Formulas maps an output file to the cells that hold a formula, whole:
// the cells format prints.
var Formulas = decl.InputsFunc(func(in fs.FS, _ string) ([]decl.Range, error) {
	p, err := sheet.Parse(in)
	if err != nil {
		return nil, err
	}
	var rs []decl.Range
	for _, name := range p.Formulas() {
		rs = append(rs, decl.Range{Path: "sheet/" + name})
	}
	return rs, nil
})

// Field maps a product file of import, one cell of the sheet, to the lines
// of the CSV export its field spans.
var Field = decl.InputsFunc(func(in fs.FS, path string) ([]decl.Range, error) {
	csvs, err := fs.Glob(in, "csv/*.csv")
	if err != nil {
		return nil, err
	}
	if len(csvs) != 1 {
		return nil, fmt.Errorf("the input holds %q, and a CSV export is one file", csvs)
	}
	first, last, err := sheet.FieldLines(in, csvs[0], strings.TrimPrefix(path, "sheet/"))
	if err != nil {
		return nil, err
	}
	return []decl.Range{{Path: csvs[0], Start: first, End: last}}, nil
})

// positions finds the lines an error points at, sheet.Positions's: each
// line it names, or the whole file for a position about the file as a
// whole, whose Line is 0. Its paths are in the input view already, so it
// doesn't read the view.
func positions(_ fs.FS, err error) []decl.Range {
	var rs []decl.Range
	for _, p := range sheet.Positions(err) {
		rs = append(rs, decl.Range{Path: p.Path, Start: p.Line, End: p.Line})
	}
	return rs
}
```

`evaluate`'s `values.txt` states `Cells`, as do the renderings the two
value lifts write of their products, `parse`'s `parsed.txt` and
`resolve`'s `order.txt`. `format`'s `formulas.txt` states `Formulas`.
Every `error.txt` states `decl.FromPositions`, and `calc`'s `stdout.txt`
and `stderr.txt` state `decl.AllInputs`.

A file lift's product declarations are output declarations too. `import`'s
`Product`, `sheet/*`, states `Field`, which receives each product file's
path as the pattern matches it, such as `sheet/B1`, and gives the lines of
the CSV that cell's field spans, through the toy's `sheet.FieldLines`. A
field spans more than one line when it is quoted and contains a newline. Steps
3 to 10 map at the grain the toy knows by then: step 10's `Export` maps each
product file to the whole CSV.

### How the files change

Every case that ran has an `inputs` file, `out/<test>/inputs`, and the
same under a variant's prefix, as the archives of steps 3 to 10 show. It
lists, for each of the case's output files, the archive sections and lines
the file's declaration maps it to. The update writes it with the case, and
a normal run compares it byte for byte, as any golden. `hypercase.json`
records what each output declaration states in `Inputs` (step 5).

`testdata/sheet/twice.txtar`, with its `cycle` variant's `calc`, `evaluate`
and `parse` cases, and its other variants, left out. A range into a path the
variant replaces maps to the variant's section:

```
A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/calc/inputs --
stdout.txt
  all inputs
-- out/calc/outcome --
passed
reads circular dangling malformed
-- out/calc/stdout.txt --
6,3
-- out/evaluate/inputs --
values.txt
  in/sheet/A1
  in/sheet/B1
-- out/evaluate/outcome --
passed
-- out/evaluate/values.txt --
A1 6
B1 3
-- out/format/formulas.txt --
A1 =B1 * 2
-- out/format/inputs --
formulas.txt
  in/sheet/A1
-- out/format/outcome --
passed
-- out/parse/inputs --
-- out/parse/outcome --
passed
reads malformed
-- out/resolve/inputs --
-- out/resolve/outcome --
passed
reads circular dangling
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/format/formulas.txt --
A1 =B1 * 2
B1 =A1
-- variant/cycle/out/format/inputs --
formulas.txt
  in/sheet/A1
  variant/cycle/in/sheet/B1
-- variant/cycle/out/format/outcome --
passed
-- variant/cycle/out/resolve/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/resolve/inputs --
error.txt
  in/sheet/A1:1-1
  variant/cycle/in/sheet/B1:1-1
-- variant/cycle/out/resolve/outcome --
passed
codes S201
reads circular dangling
```

Past a file lift, ranges point at the product.
`testdata/csv/wrapped.txtar` is a CSV whose second field the export wrapped
onto a second line:

<!-- source: walkthrough/sheets/step11/testdata/csv/wrapped.txtar -->
```
A price and a formula the export wrapped onto a second line, in a quoted field.
-- in/csv/wrapped.csv --
4,"=A1*
2"
-- flaws --
malformed
-- via/import/sheet/A1 --
4
-- via/import/sheet/B1 --
=A1*
2
-- out/calc/error.txt --
B1: more than one line
  sheet/B1:2: 2
-- out/calc/inputs --
error.txt
  via/import/sheet/B1:2-2
-- out/calc/outcome --
passed
codes S101
reads circular dangling malformed
-- out/evaluate/outcome --
stopped parse
-- out/format/outcome --
stopped parse
-- out/import/inputs --
via/import/sheet/A1
  in/csv/wrapped.csv:1-1
via/import/sheet/B1
  in/csv/wrapped.csv:1-2
-- out/import/outcome --
passed
reads out-of-range stray-quote unterminated
-- out/parse/error.txt --
B1: more than one line
  sheet/B1:2: 2
-- out/parse/inputs --
error.txt
  via/import/sheet/B1:2-2
-- out/parse/outcome --
passed
codes S101
reads malformed
-- out/resolve/outcome --
stopped parse
```

`parse`'s and `calc`'s `error.txt` point at line 2 of the product's
`sheet/B1`, `via/import/sheet/B1:2-2`. `import`'s own `out/import/inputs`,
with no files of its own to list, maps each product file, named by its
section, to the CSV lines its field spans: `B1`'s spans lines 1 and 2. The
cases stopped at `parse` have no `inputs`.

**The `inputs` format** (proposed).

- For each output file of the case, in path order, bytewise: a line of
  the file's path, then one line per range, indented two spaces. A file
  lift's product file is named by its section below the input's prefix,
  `via/<lift>/<path>`.
- A range is its archive section and its lines, `in/sheet/A1:1-1`.
  A whole file is its section alone, `in/sheet/A1`. `AllInputs` is
  `all inputs`.
- Ranges are sorted by section, then by first line, then by last. A
  repeated range appears once, overlapping or adjacent line ranges in one
  section are merged, and a whole section absorbs its line ranges.
- An output file with no ranges is its path line alone. So is an
  `error.txt` whose error has no position, and a panic's `error.txt`, which
  has no error for `Positions` to read.
- A path or a section that isn't plain is written as a Go string literal,
  `"like this"`. A name is plain when it is printable ASCII, has no colon,
  double quote or backslash, neither starts nor ends with a space, doesn't
  start with a hyphen, and isn't `all inputs`.
- A case that ran and wrote no output files has an empty `inputs`.
- Every line ends with a newline.

**The report.** `walkthrough/sheets/step11/report_test.go` runs step 9's
example over step 11's toy. Its commits contain the corpus check's findings,
and its change makes three more edits:

- `wrapped`'s `A1` becomes a formula the export wraps onto a second line, as
  it wraps `B1`.
- `twice`'s variant `cycle` writes out `A1` too, as the base has it.
- The importer's code for a field past the last column or row is
  renumbered, from `C103` to `C104`.

The plain text, `walkthrough/sheets/step11/testdata/report.txt`:

<!-- source: walkthrough/sheets/step11/testdata/report.txt -->
```
findings changed
  step11 codes
    - C103
    + C104
outcome changed
  csv/past-xfd import: passed; codes C103; reads out-of-range stray-quote unterminated -> passed; codes C104; reads out-of-range stray-quote unterminated
  sheet/divide calc: passed; reads circular dangling malformed -> passed warned; reads circular dangling malformed
  sheet/divide/perturbation/renamed calc: passed; reads circular dangling malformed -> passed warned; reads circular dangling malformed
disappeared
  sheet/blank calc: passed; codes S101; reads circular dangling malformed
    error.txt removed
  sheet/blank evaluate: stopped parse
  sheet/blank format: stopped parse
  sheet/blank parse: passed; codes S101; reads malformed
    error.txt removed
  sheet/blank resolve: stopped parse
bytes changed
  csv/wrapped calc: passed; codes S101; reads circular dangling malformed
    error.txt changed
      - via/import/sheet/B1:2-2
      + via/import/sheet/A1:2-2
  csv/wrapped import: passed; reads out-of-range stray-quote unterminated
    via/import/sheet/A1 changed
      - in/csv/wrapped.csv:1-1
      + in/csv/wrapped.csv:1-2
    via/import/sheet/B1 ranges changed
      - in/csv/wrapped.csv:1-2
      + in/csv/wrapped.csv:2-3
  csv/wrapped parse: passed; codes S101; reads malformed
    error.txt changed
      - via/import/sheet/B1:2-2
      + via/import/sheet/A1:2-2
  sheet/notes calc: passed; codes S101; reads circular dangling malformed
    error.txt changed
  sheet/notes parse: passed; codes S101; reads malformed
    error.txt changed
  sheet/notes-directory calc: passed; codes S101; reads circular dangling malformed
    error.txt changed
  sheet/notes-directory parse: passed; codes S101; reads malformed
    error.txt changed
ranges changed
  sheet/twice/variant/cycle calc: passed; codes S201; reads circular dangling malformed
    error.txt ranges changed
      - in/sheet/A1:1-1
      + variant/cycle/in/sheet/A1:1-1
  sheet/twice/variant/cycle format: passed
    formulas.txt ranges changed
      - in/sheet/A1
      + variant/cycle/in/sheet/A1
  sheet/twice/variant/cycle parse: passed; reads malformed
    parsed.txt ranges changed
      - in/sheet/A1
      + variant/cycle/in/sheet/A1
  sheet/twice/variant/cycle resolve: passed; codes S201; reads circular dangling
    error.txt ranges changed
      - in/sheet/A1:1-1
      + variant/cycle/in/sheet/A1:1-1
appeared
  sheet/empty calc: passed; codes S101; reads circular dangling malformed
    error.txt added
  sheet/empty evaluate: stopped parse
  sheet/empty format: stopped parse
  sheet/empty parse: passed; codes S101; reads malformed
    error.txt added
  sheet/empty resolve: stopped parse
```

The findings of `codes` trade `C103` for `C104`, under their own heading
before the ranks. `wrapped`'s `import` changed its product's `A1`, whose
map spans two lines of the CSV now, and `B1`'s file is as it was, its map a
line down. Its `calc` and `parse` errors point at `A1`'s second line now.
`cycle`'s ranges that named the base's `A1` name the variant's, and nothing
else of its cases changed, so they rank ranges changed. On the page,
`walkthrough/sheets/step11/testdata/report.html`, each changed file has its
input lines beside it, folded: for `wrapped`'s `calc` `error.txt`, line 2
of `via/import/sheet/B1` at `<a>`, and line 2 of `via/import/sheet/A1` at
`<b>`, with what changed in `A1`.

### Rules

- Each output declaration states `Inputs`. A map is a
  `func(in fs.FS, path string) ([]Range, error)`, given as
  `decl.InputsFunc`. It works per output file, and receives the case's input
  view, the one `RenderError` receives; for a file lift's own
  declarations, its `Product` included, that is the lift's input view. It
  is called for each file of each run of the case, so it is a function of
  its arguments alone. `AllInputs` is the explicit escape, which the case's
  `inputs` and the registry show as such. There is no default.
- Only a declaration whose pattern is exactly `error.txt` states
  `FromPositions`, and never one in a `Product`. One whose pattern matches
  `error.txt` states no `InputsFunc`, so an `error.txt` states
  `FromPositions` or `AllInputs`. Registration refuses the others.
- Every package that registers a declaration stating `FromPositions`,
  owned or used, supplies `Positions func(in fs.FS, err error) []Range`,
  which finds where an error points. It receives the case's input view,
  the one `RenderError` receives, so it can read what turns a position into
  a path in the view, such as a file that names the root a loader's
  absolute positions are under. It may be called for such a declaration's
  `error.txt` on any run of its case, so it is a function of its arguments
  alone.
- A declaration that states nothing fails the run, naming it and what it
  can state, as a missing description does (step 3). So does
  `FromPositions` in a project with no `Positions`. The cases still run and
  the update writes their outputs. It writes no `inputs` for a case with a
  file of a declaration that fails the run, and leaves one the case has as
  it is; every other case gets its own.
- `Range{Path, Start, End}` uses lines counted from 1, `End` included, in
  the case's input view, and `0, 0` means the whole file.
- A case has one input view: its input's trees, with a variant's overlay
  and deletions applied; past a file lift, that lift's product, and past
  several, the last one's. A range that names no lines of it is bad: a path
  that isn't a clean slash path, that the view lacks, or that is a
  directory; a negative line; one of `Start` and `End` 0 and not the other;
  an `End` before its `Start`, or past the file's last line.
- The framework maps each range to the section a normal run reads the file
  from: `in/<path>`; a variant's own file, even one equal to the base's, at
  `variant/<name>/in/<path>`; a perturbation's own file at
  `perturbation/<name>/in/<path>`, and one it inherits at `in/<path>`; past a
  file lift, `via/<lift>/<path>` below the input's prefix.
- A range through a `via/` product stops at the product's lines (proposed):
  it names a `via/<lift>/…` section, and is not followed back through the
  lift's own `inputs`.
- A bad range, an error or a panic in an `InputsFunc`, and a panic in
  `Positions` fail the case. The failure names the file, what gave its
  ranges and the range, and says what to fix, and the update writes nothing
  for that case. When the case is a file lift's, the fault is the owner's
  verdict on the lift's case, as is anything else that keeps that case from
  being written (step 10). In the owner's update, every case past the lift
  fails and is not written either. A normal run reads what the lift's case
  commits: where the archive has it, the cases past the lift run on the
  committed product, and where it doesn't, as for an input no update has
  written, they fail on the files they lack. A package that only uses the
  lift judges its case under a bare Project, whose `Positions` finds
  nothing, so a `Positions` that panics fails no case past the lift there,
  and that package's update writes them.
- A case with any file that can't be judged, such as an output no
  declaration matches, has its `inputs` neither compared nor written.
- A known gap without `inputs` gains it on update, as with `outcome` at
  step 8, when its other files match today's run; an update never changes
  or removes an `inputs` the case has. So an edit that shifts lines a
  known gap maps fails that case until a person deletes its files.
  Whole-file ranges never shift.
- An `inputs` beside a skipped or stopped case is an orphan, as any output
  the run no longer produces is (step 3), until a person removes it.
- `hypercase strip` removes `inputs` with its test, keeps it with a known
  gap, and removes it under `--gaps`. Stripping a file lift's
  test removes its `via/` sections, which other cases' committed `inputs`
  still name, until the update rewrites both.
- The registry records, for each output and product declaration,
  `"inputs"`: `"func"`, `"positions"`, `"all"`, or `"none"` for one that
  states nothing; and `"positions"`, whether the project supplies
  `Positions`. The root-package check compares what each of a lift's
  declarations states across the packages that own or use it, among its
  outputs and `productFiles` (step 10).
- So the report stays a pure function of repository files, and range
  changes show in pull-request diffs. The cost is line-shift churn in
  edited sections.
- The report reads a case's `inputs` as its maps, not as one of its files:
  it never lists `inputs` among the case's files, and a change to it alone
  ranks no case bytes changed. A case whose files are the same at both
  revisions, and whose `inputs` differs byte for byte, less its maps of a
  product the report leaves out (step 10), ranks ranges changed, a fifth
  rank, after bytes changed and before appeared.
- In the plain text, under a file whose map changed, each range only in
  `<a>`'s map, marked `-`, then each only in `<b>`'s, marked `+`.
  A file whose map alone changed is listed as `ranges changed`.
- On the page, each changed file has its input lines: the lines of the
  ranges its map gives at each revision, from the archive at that revision,
  marked by which revision's ranges include them, and the line diff of a
  section whose lines changed, once per change. A file that depends on all
  inputs, or comes from no ranges, says so. The page shows at most 20 lines
  of a range and 80 beside a file, and says what it leaves out.
- A range into a section its revision's archive lacks, or past the
  section's last line, is a problem there, and the page shows none of its
  lines. What may not be what the case read carries a note: the lines of a
  product past a file lift whose case a gaps line marks while it has
  committed files; the own inputs of a perturbation's variant that no
  registry owns; and the map of a case with a file whose declaration
  states nothing, or `FromPositions` in a project with no `Positions`,
  whose `inputs` no update writes.
- A case that ran with no `inputs` is a problem, and so is an `inputs`
  that can't be read, that maps a file the case lacks or doesn't map one it
  has, or that sits beside a case that didn't run.
- The descriptions give each output and product declaration's statement,
  and for `FromPositions`, whether the project supplies `Positions`.
- The report reads each package's findings, under its `testdata/checks/`, at
  both revisions: each check its registry lists, with the check's
  description. Under the heading `findings changed`, after the problems and
  before the ranks, it lists each check whose findings differ, by its
  package's directory and its name: each finding only at `<a>`, marked `-`,
  then each only at `<b>`, marked `+`, each quoted where it contains an ASCII
  control character other than a tab, such as a carriage return. The page
  adds the check's description, from `<b>`, or from `<a>` where `<b>` lists
  none. A listed check with no findings file, or with something other than a
  regular file in its place, a findings file not as an update writes it, and
  any other file under `testdata/checks/` are problems at their revision,
  and the check shows no change there.
- Requiring `Inputs` breaks every project's declarations, which is why it
  comes last of the steps that change them.

### What can now be seen

- Which input lines each output came from, in the archive beside it, and in
  a pull request's diff when they move. A changed `values.txt` has the cells
  it depends on beside it.
- Which overlay a variant's output depends on: `cycle`'s `resolve` error
  points at `variant/cycle/in/sheet/B1`, the line the variant changed.
- Through a file lift, which CSV lines each cell came from: `wrapped`'s
  `B1` spans lines 1 and 2 of the CSV.
- Where a declaration gives no map, and says so: `calc`'s stdout reads
  `all inputs`.
- In the report, each changed file beside the input lines it came from at
  both revisions, and a change to ranges alone ranked on its own.
- Which corpus checks' findings a change moved, above every case it moved.

## 12. Hypotheses

### What step 11 leaves

Outcomes, the report and corpus checks say what each case did. They don't
say why groups of cases move together.

### What the author writes

A **hypothesis** is a claim that relates several runs. Formal methods calls
such a claim a **hyperproperty**, and the `hyper` in the name refers to
that. A hypothesis names a property, classifies every input under the
corpus root by it, and predicts, test by test, the outcome of the cases of
inputs that have it and of inputs that have its opposite.

A **property** is a fact about an input, a `decl.Property` with a name and
a description, registered with `Register` as a flaw is. It is apart from
the flaws tests read (step 4): `t.Has` takes flaws only, and a hypothesis
never reads them. An input's **polarity** for a property P is P, anti-P or
neither, and it is a fact about the input. P is a property of the input,
never of the system under test. Neither means no prediction can be made
from the input.

`walkthrough/sheets/step12/corpus_test.go` declares the property `cyclic`
and the hypothesis `circular`, and its `init` registers `cyclic` and owns
`circular`:

<!-- source: walkthrough/sheets/step12/corpus_test.go#hypothesis -->
```go
var cyclic = decl.Property{
	Name:        "cyclic",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

var circular = hypercase.Hypothesis{
	Name:        "circular",
	Description: "resolve refuses a sheet with a cycle and accepts one without, evaluate is stopped at resolve on a sheet with a cycle, and format's outcome doesn't depend on whether a sheet has one.",
	Property:    cyclic,
	Predicate:   hasCycle,
	Predictions: []hypercase.Prediction{
		{Test: "resolve", P: "passed; codes S201", AntiP: "passed"},
		{Test: "evaluate", P: "stopped resolve"},
		{Test: "format", SameOutcome: true},
	},
}
```

A **prediction** names a test, and what it predicts of that test's cases:
`P`, the outcome of the case of each input whose polarity is P; `AntiP`,
the outcome of the case of each anti-P input; and `SameOutcome`, that over
each **pair**, a base and one of its variants, one P and the other anti-P,
the two cases have the same outcome. An outcome is written as an outcome
file's lines (step 8) joined by `; `, with no `reads` line. Nothing labels
a test P, anti-P or neutral: a prediction says what it predicts of each
polarity, and nothing more.

An input's polarity comes from two sources. An archive states it by hand,
in a `properties` section: the line `cyclic` states P, and `anti cyclic`
states anti-P. A hand-written variant states its own, in
`variant/<name>/properties`, and takes nothing from its base's.
`loop.txtar` states `cyclic`, and `twice.txtar` states `anti cyclic`, which
its variant `cycle` contradicts:

<!-- sections: walkthrough/sheets/step12/testdata/sheet/twice.txtar properties variant/cycle/properties -->
```
-- properties --
anti cyclic
-- variant/cycle/properties --
cyclic
```

The other source is the hypothesis's **predicate**, which classifies each
input from its value of a type: a corpus type, or a type a lift reaches.
`hasCycle` reads `parse`'s product, the parsed sheet:

<!-- source: walkthrough/sheets/step12/corpus_test.go#predicate -->
```go
var hasCycle = hypercase.Predicate[*sheet.Parsed]{
	Description: "Neither where a formula refers to a missing cell, which resolve reports before any cycle; P where the formulas make a cycle; anti-P otherwise.",
	Classify: func(p *sheet.Parsed) (hypercase.Polarity, error) {
		refs := p.Refs()
		for _, rs := range refs {
			for _, r := range rs {
				if _, ok := refs[r]; !ok {
					return hypercase.Neither, nil
				}
			}
		}
		state := map[string]int{} // 1 while a cell's references are visited, 2 after
		var onCycle func(c string) bool
		onCycle = func(c string) bool {
			if state[c] != 0 {
				return state[c] == 1
			}
			state[c] = 1
			for _, r := range refs[c] {
				if onCycle(r) {
					return true
				}
			}
			state[c] = 2
			return false
		}
		for _, c := range slices.Sorted(maps.Keys(refs)) {
			if onCycle(c) {
				return hypercase.P, nil
			}
		}
		return hypercase.AntiP, nil
	},
}
```

A sheet with a missing reference is neither, cycle or not: `resolve` fails
on it with `S202` before it looks for a cycle, so the hypothesis predicts
nothing of it.

### How the files change

The update evaluates each hypothesis once the package's cases have run, as
the subtest `checks/<name>`, as it runs a corpus check (step 8), and
writes its findings to `<pkg>/testdata/checks/<name>.txt`. They have one
line for every input under the corpus root, its polarity and where the
polarity came from, and one for each case that breaks a prediction, a
**violation**. `step12/testdata/checks/circular.txt`:

<!-- source: walkthrough/sheets/step12/testdata/checks/circular.txt -->
```
polarity csv/loop: P, by the predicate through import, then parse
polarity csv/open-quote: unclassified; converting stopped at import before the predicate
polarity csv/past-xfd: unclassified; converting stopped at import before the predicate
polarity csv/prices: anti-P, by the predicate through import, then parse
polarity csv/stray-quote: unclassified; converting stopped at import before the predicate
polarity csv/wrapped: unclassified; converting stopped at parse before the predicate
polarity sheet/blank: unclassified; converting stopped at parse before the predicate
polarity sheet/directory: unclassified; converting stopped at parse before the predicate
polarity sheet/divide/perturbation/looped: P, by the predicate through parse
polarity sheet/divide/perturbation/renamed: anti-P, by the predicate through parse
polarity sheet/divide: anti-P, by the predicate through parse
polarity sheet/last-row-ref: neither, by the predicate through parse
polarity sheet/last-row: P, by the predicate through parse
polarity sheet/loop/perturbation/looped: P, by the predicate through parse
polarity sheet/loop/perturbation/renamed: P, by the predicate through parse
polarity sheet/loop: P, stated and by the predicate through parse
polarity sheet/missing/perturbation/renamed: neither, by the predicate through parse
polarity sheet/missing: neither, by the predicate through parse
polarity sheet/negative/perturbation/looped: P, by the predicate through parse
polarity sheet/negative/perturbation/renamed: unclassified; converting stopped at parse before the predicate (known gap: sheet/negative/perturbation/renamed parse)
polarity sheet/negative/variant/doubled: unclassified; converting stopped at parse before the predicate (known gap: sheet/negative/variant/doubled parse)
polarity sheet/negative/variant/summed: unclassified; converting stopped at parse before the predicate (known gap: sheet/negative/variant/summed parse)
polarity sheet/negative: unclassified; converting stopped at parse before the predicate (known gap: sheet/negative parse)
polarity sheet/notes-directory: unclassified; converting stopped at parse before the predicate
polarity sheet/notes: unclassified; converting stopped at parse before the predicate
polarity sheet/prices/perturbation/looped: P, by the predicate through parse
polarity sheet/prices/perturbation/renamed: anti-P, by the predicate through parse
polarity sheet/prices: anti-P, by the predicate through parse
polarity sheet/stray: unclassified; converting stopped at parse before the predicate
polarity sheet/twice/perturbation/looped: P, by the predicate through parse
polarity sheet/twice/perturbation/renamed: anti-P, by the predicate through parse
polarity sheet/twice/variant/cycle-missing: neither, by the predicate through parse
polarity sheet/twice/variant/cycle: P, stated and by the predicate through parse
polarity sheet/twice/variant/missing: neither, by the predicate through parse
polarity sheet/twice: anti-P, stated and by the predicate through parse
```

Every case meets its predictions, so it has no violation. Each polarity
the predicate gave names the lifts it followed: `through import, then
parse` for a CSV export, whose path to the parsed sheet runs through the
file lift. Where lifting stops before the predicate's type, the predicate
gives nothing, and the line says where lifting stopped, and names the
known gap on that lift's case, if any.

A violation names the input, the test, the outcome predicted, the polarity
it was predicted for and where that came from, and the outcome committed.
Its known gap, the case's own or the one on the lift where lifting
stopped, follows it.

The registry lists the package's properties under `properties`, each with
its description, and gives each hypothesis an entry in `checks`, beside
the corpus checks, whose `hypothesis` records its property, its
predicate's description, type, corpora and path from each, or `null` for
none, and its predictions, each with `p`, `antiP` and `sameOutcome`. A
corpus check's `hypothesis` is `null`.

A change that breaks a prediction, once the update writes the outcomes it
moves, shows as new violation lines in the findings' diff, and in the
report and `hypercase view`, which list each check whose findings
changed (steps 9 and 11).

The report and the view read `properties` sections, and list a stated
property no registry lists as a problem, as they do a stated flaw
(step 9). A `properties` section they can't parse fails them. They show
no statements beside an input's flaws.

### Rules

**Registration.** A property and a hypothesis are named under the naming
rule. A hypothesis's name is unique among the package's corpus checks and
hypotheses, whose findings share `testdata/checks/`. A hypothesis names a
property and gives at least one prediction. Registration refuses, naming
the hypothesis and what to change:

- a prediction whose test is no name, or a hypothesis that predicts one
  test twice;
- a prediction that predicts nothing;
- an outcome that isn't one, or that names the flaws the test reads;
- `SameOutcome` beside a P outcome and an anti-P outcome that differ,
  which contradicts itself on every pair;
- a predicate with no `Classify`;
- a second predicate for one property in the package.

**Before any case runs.** The run fails on a hypothesis whose property the
package doesn't register, or registers with another description, and on a
property, a hypothesis or a predicate with no description, under step 3's
rule. A predicate's path from each corpus type is planned as a test's is
(step 6): one path, or no case runs.

**Polarity.**

- Where a statement and the predicate agree, the input has that polarity,
  from both. Where only one classifies the input, that one gives it.
- Where they disagree, P against anti-P or a stated polarity against the
  predicate's neither, the hypothesis fails every run, updates included,
  naming each input and the lifts the predicate followed, and an update
  writes no findings for it.
- An input no source classifies is **unclassified**, a state apart from
  neither, which no prediction applies to.
- A perturbation gives no properties and keeps none: its variants are
  classified by the predicate alone.
- A corpus root has at most one predicate per property, so an input's
  polarity is one fact. The root-package check refuses a second in another
  package, and a property two packages register with different
  descriptions, and a `properties` line that names a property no registry
  under the corpus root lists.

**Evaluation.** The predicate runs in the owner's run, once per input, on
the value the input's cases read: past a file lift, in a normal run, the
committed product. Its error or panic fails the hypothesis. So does:

- a hypothesis that classifies no input P or anti-P, which predicts
  nothing;
- an input whose subtest ran and ended before the predicate, as the
  owner's variant of a perturbation that failed on the base does;
- a prediction of a test no case under the corpus root is of, and a
  predicted `stopped <lift>` whose lift is on none of the test's paths.

A case meets a prediction when its committed outcome has the predicted
state, detail and codes. A case with no outcome file meets none.

A hypothesis reads the cases as they are committed when it runs, as a
corpus check does (step 8). Where it predicts another package's test, as
`circular` predicts `step12/format`'s `format`, its findings can take a
second update to settle. For the same reason, an update skips a
hypothesis whose every fault another package's update may yet settle,
by writing its registry: a prediction of the last bullet, of a test the
package doesn't register, and classifying no input while an input it
would classify, by a statement or its predicate, is of no case, since no
registry has a test over its corpus. A normal run fails on it. A fault
that rests on the package's own tests fails the update, since the
package wrote its registry before its checks run.

Where an input's subtest doesn't run, as under `-run` or `-skip`, or in a
package that doesn't own a perturbation that failed on the base, a
hypothesis whose predicate reaches the input is skipped, saying why. One
with no predicate is evaluated from the committed files.

**Findings.** They are a golden, as a corpus check's are: a normal run
fails while the committed file differs from what the evaluation gives, and
an update writes it. A violation fails nothing on its own: it is the
claim's verdict, committed and shown by its diff.

### What can now be seen

- One claim over many cases, and every input's polarity for it, in one
  file.
- A change that breaks the claim, as violation lines in the findings'
  diff, and among the checks whose findings changed in the report.
- A change to a lift a predicate reads that reclassifies an input, as its
  polarity line's diff, naming the lift, even where no violation moves.
- Where a statement and what the code makes of the input disagree, as a
  failure naming both.
