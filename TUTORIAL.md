# Tutorial

This tutorial takes one Go test from a table test to hypercase in eleven
steps. Part 1 builds the test matrix. Part 2 inspects changes, as a developer
might when reviewing a PR. Part 3 adds a second implementation of the code
under test and checks that both implementations give the same results.

Test suites written with AI quickly outgrow what a person can read test by
test. hypercase adds structure so you can see the whole suite at once. To do
this, you only need to learn a handful of names that each project defines for
its own suite; each relevant step lists those important names at the top.

The system under test is `walkthrough/sheets/sheet`, a toy spreadsheet package.
A sheet is a fixed-width ASCII table that contains numbers or formulas:

```
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
```

`sheet.EvalTable` parses the table, resolves references, and returns the
evaluated table:

```
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
```

# Part 1: Building the matrix

Each step adds one feature to the test.

## 1. A table test

We start with a plain Go table test in `evaluate_test.go`. Each row has an
input sheet and its expected output:

<!-- source: walkthrough/sheets/tutorial/step01/evaluate_test.go -->
```go
package step01

import (
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

func TestEvaluate(t *testing.T) {
	tests := []struct {
		name string
		in   string
		out  string
	}{
		{
			name: "twice",
			in: `
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
`,
			out: `
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
`,
		},
		{
			name: "prices",
			in: `
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | =A1+B1  |         |
`,
			out: `
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | 10      |         |
`,
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := sheet.EvalTable(tt.in)
			if err != nil {
				t.Fatal(err)
			}
			want := strings.TrimPrefix(tt.out, "\n")
			if got != want {
				t.Errorf("got:\n%s\nwant:\n%s", got, want)
			}
		})
	}
}
```

`go test -v ./tutorial/step01` runs one subtest per row.

## 2. Output files

Assertions in test code only catch what you think to check, and checking
everything often means re-implementing the system under test. Committing each
expected output as a file lets you catch any change in behavior over time as a
diff to review.

In `evaluate_test.go`, each test case no longer specifies `out` inline;
instead, it compares the result against `testdata/<name>_golden.txt`. When a
diff is intended, update the file:

<!-- source: walkthrough/sheets/tutorial/step02/evaluate_test.go -->
```go
package step02

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

func TestEvaluate(t *testing.T) {
	tests := []struct {
		name string
		in   string
	}{
		{
			name: "twice",
			in: `
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
`,
		},
		{
			name: "prices",
			in: `
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | =A1+B1  |         |
`,
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := sheet.EvalTable(tt.in)
			if err != nil {
				t.Fatal(err)
			}
			wantPath := filepath.Join("testdata", tt.name+"_golden.txt")
			want, err := os.ReadFile(wantPath)
			if err != nil {
				t.Fatal(err)
			}
			if got != string(want) {
				t.Errorf("%s differs:\ngot:\n%s\nwant:\n%s", wantPath, got, want)
			}
		})
	}
}
```

The expected output lives in `twice_golden.txt`:

<!-- source: walkthrough/sheets/tutorial/step02/testdata/twice_golden.txt -->
```
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
```

## 3. Inputs

> [!NOTE]
> Names to remember:
>
> - `sheet`, a corpus
> - `evaluate`, a test

Keeping inputs in Go code requires editing Go code to add a new input.
hypercase stores each **input** in a single
[txtar](https://pkg.go.dev/golang.org/x/tools/txtar) file:

- A header comment describing the input.
- `in/` sections containing the input files.

The files under `testdata/sheet/` form the **corpus** `sheet`.

The table loop becomes a hypercase **test** (`hypercase.Suite`), which runs on
every input in its corpus. An input and a test name a **base case**. The test's
result on the input, in Go, is a **hypercase**.
The test receives the input as an `fs.FS` and a `*hypercase.T`, which wraps
`testing.TB` and writes the hypercase's output files. See `evaluate_test.go`:

<!-- source: walkthrough/sheets/tutorial/step03/evaluate_test.go -->
```go
package step03

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

func init() {
	hypercase.Register(
		tutorial.Project,
		// Root directory that anchors this suite's corpus files.
		hypercase.Root("tutorial/step03"),
		// Checks the whole corpus root for unused inputs and stale outputs.
		hypercase.RootPackage(),
		evaluate,
	)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{
			Pattern:     "table.txt",
			Description: "The evaluated sheet as a fixed-width ASCII table.",
			// Which input files this output depends on.
			Inputs: decl.AllInputs,
		},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		out, err := sheet.EvalTableFS(in)
		if err != nil {
			t.Fatal(err)
		}
		t.WriteFile("table.txt", out)
	},
}

// Runs every hypercase registered in this package.
func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

`twice.txtar` is written by hand:

<!-- source: walkthrough/sheets/tutorial/step03/testdata/sheet/twice.txtar -->
```
A1 is twice B1.
-- in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
```

hypercase writes the rest: each hypercase's outputs, and a registry of everything
the package registered. It writes them in the package's **harness
directory**, at the top of the package's git repository, the nearest directory
at or above it with a `.git`, so the package has to be in one. The harness
directory is under `testdata/hypercase/go/`, where `go` is the language the
tests are written in, and is named by the package's path from the top, each
`/` written `~`, or `_top` for a package at the top itself. This step's has
these files:

<!-- tree: testdata/hypercase/go/walkthrough~sheets~tutorial~step03 -->
```
registry.json
sheet/prices.hypercase
sheet/twice.hypercase
```

The registry, `testdata/hypercase/go/walkthrough~sheets~tutorial~step03/registry.json`,
records the package's corpus root, the directory `testdata/` is in. An
input's outputs are in one **packed file**, at the input's path from
`testdata/` with `.hypercase` in place of `.txtar`: here
`sheet/twice.hypercase`. Each file hypercase writes for the input is a
member of it, named `out/`, the test's name and the file's name. A member is
a header line, `==`, its name, its length in bytes and `==`, then exactly
that many bytes, then a newline:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step03/sheet/twice.hypercase -->
```
== out/evaluate/inputs 23 ==
table.txt
  all inputs

== out/evaluate/outcome 7 ==
passed

== out/evaluate/table.txt 96 ==
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |

```

`table.txt` is the expected output, `outcome` records whether the hypercase
passed, and `inputs` records each output's declared inputs.

Give the repository's `.gitattributes` the line
`testdata/hypercase/** -text -merge linguist-generated`, so that git keeps
these files' bytes as hypercase writes them, a merge that finds both
branches changed one keeps one side and marks it conflicted, and GitHub
folds them in a pull request's diff. A member's length counts its bytes as
hypercase wrote them, so a packed file whose line ends git changed, or that
a merge left conflict markers in, is one no run can read.

hypercase writes these files during an **update**: a run of the tests with the
project's update variable set to 1. `tutorial.Project` is a `decl.Project`,
and its `UpdateVar` field names that variable, so here an update is
`SHEETS_UPDATE_GOLDEN=1 go test ./...`, run in the module's root. Each
registry records its update: the command, and the directory to run it in, from
the top of the repository, here `walkthrough/sheets`. A message that finds a
registry stale names its update. A normal run, `go test ./...`, writes
nothing. It compares what the tests produce, and what the package registers,
with the committed files, and fails when they differ. Both kinds of run also
fail when the committed files have an output that the tests no longer produce.
An update leaves that output in place, so you remove it by hand: its header
line, its bytes and the newline after them. Nobody merges these files by
hand: where a merge marks one conflicted, take the main branch's side of
every file under `testdata/hypercase/`, run the update until it changes
nothing, and run the tests.

## 4. Expected errors

Invalid inputs belong in the corpus too, so tests need a way to tell expected
errors from real bugs—even when inputs and tests are written separately. A
**flaw** (`decl.Flaw`) names a known invalid condition in an input that tests
can check for.

An input declares its flaws in a `flaws` section. In `loop.txtar`, the sheet
has a circular reference and lists `circular`.

<!-- source: walkthrough/sheets/tutorial/step04/testdata/sheet/loop.txtar -->
```
A1 and B1 refer to each other.
-- in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | =B1     | =A1     |
2 |         |         |
-- flaws --
circular
```

A test checks for flaws it expects with `t.Has`. In `evaluate_test.go`,
`init` registers `circular`. `evaluate` declares `error.txt`, and passes when
`sheet.EvalTableFS` returns an error on a `circular` input:

<!-- source: walkthrough/sheets/tutorial/step04/evaluate_test.go -->
```go
package step04

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

// A flaw names a known invalid condition in an input.
var circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

func init() {
	hypercase.Register(
		tutorial.Project,
		hypercase.Root("tutorial/step04"),
		hypercase.RootPackage(),
		circular,
		evaluate,
	)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "table.txt", Description: "The evaluated sheet as a fixed-width ASCII table.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		out, err := sheet.EvalTableFS(in)
		if err != nil {
			// Only fail if this input did not declare the circular flaw.
			if !t.Has(circular) {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			// Records the error message in error.txt.
			t.WriteError(err)
			return
		}
		if t.Has(circular) {
			t.Error("evaluated a circular sheet")
		}
		t.WriteFile("table.txt", out)
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

On `loop`, `evaluate` records the error in `error.txt`:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step04/sheet/loop.hypercase#out/evaluate/error.txt -->
```
== out/evaluate/error.txt 22 ==
A1 -> B1 -> A1: cycle

```

The `reads` line in `outcome` lists each flaw that the input states and the
test checked with `t.Has`:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step04/sheet/loop.hypercase#out/evaluate/outcome -->
```
== out/evaluate/outcome 22 ==
passed
reads circular

```

An input that states no flaws, such as `twice.txtar`, has no `reads` line.

## 5. Gaps

Sometimes you find a bug in the system under test and want to commit a
reproducing input before fixing it, without breaking CI or hiding the bug
behind a skip. A **gap** lets you commit that failing hypercase by adding a `gaps`
section. Each line of the section names a test and its language, as
`evaluate/go`, then says what the right behavior is and names the tracking
issue. hypercase records the test's current outputs, and its failure message
in `failure`, beside them.

`sheet.EvalTableFS` currently rejects negative numbers like `-3`. This step
changes no Go code—it adds `negative.txtar` with a gap for `evaluate`.

<!-- source: walkthrough/sheets/tutorial/step05/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | -3      |         |
2 |         |         |
-- gaps --
evaluate/go A negative number is valid, and evaluates to itself. Waits on sheets#3.
```

In the harness directory, `sheet/negative.hypercase` has `evaluate`'s message
in its member `out/evaluate/failure`:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step05/sheet/negative.hypercase#out/evaluate/failure -->
```
== out/evaluate/failure 45 ==
can't evaluate the sheet: A1: unexpected "-"

```

As long as `evaluate` keeps failing with the exact same outputs and `failure`
message, the test run passes. If the outputs or `failure` message change, or
once the bug is fixed and `evaluate` passes, hypercase fails the run so you
review the change or remove the gap.

## 6. Morphisms

> [!NOTE]
> New names to remember:
>
> - `parse`, a morphism
> - `cells`, a format

Until now, `evaluate` has done two jobs at once: parsing the ASCII table and
evaluating its formulas. Because both live in one test, an input that exposes
a parse bug (`negative.txtar`) shows up as an `evaluate` failure. A
**morphism** splits that upstream step into its own test, and passes its
result to downstream tests. A morphism turns an input of one type into a
product of another, and morphisms chain. Morphisms do not have to produce
readable files, though writing them here lets you inspect the intermediate
output.

To split parsing out of `evaluate`, we add `parse_test.go`. It declares the
**formats** `sheet` and `cells`, whose types are `Sheet` and `Cells`, and
adds a `parse` morphism that turns a `Sheet` into one file per non-empty cell
under `via/parse/cells/`.

<!-- source: walkthrough/sheets/tutorial/step06/parse_test.go -->
```go
package step06

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
	"github.com/sdboyer/jenny"
)

// Wrapping fs.FS in distinct types lets hypercase wire morphisms to tests.
type Sheet struct{ fs.FS }
type Cells struct{ fs.FS }

var sheetFormat = decl.Format[Sheet]{
	Dir:         "sheet",
	Description: "A spreadsheet as a fixed-width ASCII table in in/sheet/table.txt.",
}

var cellsFormat = decl.Format[Cells]{
	Dir:         "cells",
	Description: "Parsed spreadsheet cells, one file per cell under cells/.",
}

var parser = jenny.For[Sheet]().New("parse", func(in Sheet) (jenny.Files, error) {
	return tutorial.Files(sheet.ParseTableFS(in))
})

var parse = hypercase.FileMorphism[Sheet, Cells]{
	Name:        "parse",
	Description: "Parses the ASCII table into one file per non-empty cell.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "Why the sheet can't be parsed.", Inputs: decl.AllInputs},
	},
	// Product declares the files this morphism passes to downstream tests.
	Product: []decl.Output{
		{Pattern: "cells/*", Description: "One file per non-empty cell.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in Sheet) (jenny.Files, error) {
		fl, err := parser.GenerateWith(t.Calls, in)
		if err != nil {
			t.Errorf("can't parse the sheet: %v", err)
		}
		return fl, err
	},
}
```

With parsing moved out, `evaluate_test.go` shrinks to evaluation alone:
`evaluate` switches its input from raw `fs.FS` to `Cells` (calling
`sheet.EvalCellsFS` instead of `sheet.EvalTableFS`), and `init` registers
`sheetFormat`, `cellsFormat`, and `parse`.

<!-- source: walkthrough/sheets/tutorial/step06/evaluate_test.go -->
```go
package step06

import (
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

var circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

func init() {
	hypercase.Register(
		tutorial.Project,
		hypercase.Root("tutorial/step06"),
		hypercase.RootPackage(),
		circular,
		sheetFormat,
		cellsFormat,
		// Own registers parse so this package runs and records its hypercases.
		hypercase.Own(parse),
		evaluate,
	)
}

var evaluate = hypercase.Suite[Cells]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "table.txt", Description: "The evaluated sheet as a fixed-width ASCII table.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in Cells) {
		out, err := sheet.EvalCellsFS(in)
		if err != nil {
			if !t.Has(circular) {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(circular) {
			t.Error("evaluated a circular sheet")
		}
		t.WriteFile("table.txt", out)
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

On a valid input like `twice.txtar`, `parse` writes one file per non-empty
cell, each a member of `sheet/twice.hypercase` under `via/parse/cells/`, and
`evaluate` runs on those files. `A1` has its formula:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step06/sheet/twice.hypercase#via/parse/cells/A1 -->
```
== via/parse/cells/A1 6 ==
=B1*2

```

`B1` has its number:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step06/sheet/twice.hypercase#via/parse/cells/B1 -->
```
== via/parse/cells/B1 2 ==
3

```

`evaluate` gives the same `table.txt` as before:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step06/sheet/twice.hypercase#out/evaluate/table.txt -->
```
== out/evaluate/table.txt 96 ==
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |

```

On `negative.txtar`, `parse` fails and produces no cell files, so `evaluate`
never runs. Its outcome is `stopped parse`, which says that the input stopped
at `parse`:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step06/sheet/negative.hypercase#out/evaluate/outcome -->
```
== out/evaluate/outcome 14 ==
stopped parse

```

Because parsing is now its own test, the gap moves from `evaluate` to `parse`:

<!-- source: walkthrough/sheets/tutorial/step06/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | -3      |         |
2 |         |         |
-- gaps --
parse/go A negative number is valid, and parses as a number. Waits on sheets#3.
```

## 7. Variants

Many useful test inputs are small variations on an existing one. Copying a
whole input into a separate file hides the relationship between them and lets
them drift apart. A **variant** attaches a modified input to an existing base
input, inheriting all unchanged files from the base and declaring its own
flaws.

Because each sheet in this tutorial is a single file (`table.txt`), a variant
here replaces that whole file. On larger multi-file inputs, a variant only
overrides the specific files that differ.

This step changes no Go code. In `twice.txtar`, we add a `cycle` variant
that changes `B1` to `=A1`, describes the edit in `about`, and declares
`circular` under `flaws`.

<!-- sections: walkthrough/sheets/tutorial/step07/testdata/sheet/twice.txtar variant/cycle/about variant/cycle/flaws variant/cycle/in/ -->
```
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | =A1     |
2 |         |         |
```

hypercase runs `parse` and `evaluate` on `cycle` just like any other input,
and writes its files in `sheet/twice.hypercase`, as members under
`variant/cycle/`. In the matrix, `twice` shows 2 hypercases under each test,
the test's results on the base input and on `cycle`, and expands to show the
base input alongside `cycle`.

## 8. Perturbations

Hand-written variants work for one-off edits, but repeating the same edit by
hand across every input does not scale. A **perturbation** generates a variant
for every input of a format using one mechanical edit.

We add `looped_test.go` to define `looped`: it replaces a sheet's first cell
with a self-reference (`=A1`) and marks each generated variant with the
`circular` flaw.

<!-- source: walkthrough/sheets/tutorial/step08/looped_test.go -->
```go
package step08

import (
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
	"github.com/sdboyer/jenny"
)

var looped = decl.Perturbation[Sheet]{
	Name:        "looped",
	Description: "The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.",
	// Flaws that the perturbation introduces on every generated variant.
	Gives: []decl.Flaw{circular},
	// Reports whether the perturbation is applicable to this input.
	Probe: func(base Sheet) (why string, ok bool) { return sheet.LoopableTable(base) },
	// Generates the variant's modified input files.
	Jenny: jenny.For[Sheet]().New("looped", func(base Sheet) (jenny.Files, error) {
		return tutorial.Files(sheet.LoopTable(base))
	}),
}
```

In `parse_test.go`, `sheetFormat` attaches `looped` to `Sheet`.

<!-- source: walkthrough/sheets/tutorial/step08/parse_test.go#type -->
```go
var sheetFormat = decl.Format[Sheet]{
	Dir:           "sheet",
	Description:   "A spreadsheet as a fixed-width ASCII table in in/sheet/table.txt.",
	Perturbations: []decl.Perturbation[Sheet]{looped},
}
```

In `evaluate_test.go`, `init` registers `looped` with `hypercase.Own`.

<!-- source: walkthrough/sheets/tutorial/step08/evaluate_test.go#register -->
```go
func init() {
	hypercase.Register(
		tutorial.Project,
		hypercase.Root("tutorial/step08"),
		hypercase.RootPackage(),
		circular,
		sheetFormat,
		cellsFormat,
		hypercase.Own(parse, looped),
		evaluate,
	)
}
```

hypercase generates a `looped` variant for every `sheet` input, such as
`twice.txtar`, and runs `parse` and `evaluate` on it just like a hand-written
variant. The variant's files, its inputs among them, are members of
`sheet/twice.hypercase` under `perturbation/looped/`. Its
`in/sheet/table.txt` has `A1` refer to itself:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step08/sheet/twice.hypercase#perturbation/looped/in/sheet/table.txt -->
```
== perturbation/looped/in/sheet/table.txt 96 ==
  |    A    |    B    |
--+---------+---------+
1 | =A1     | 3       |
2 |         |         |

```

`evaluate` records the cycle in `out/evaluate/error.txt`:

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step08/sheet/twice.hypercase#perturbation/looped/out/evaluate/error.txt -->
```
== perturbation/looped/out/evaluate/error.txt 16 ==
A1 -> A1: cycle

```

If a perturbation's `Probe` declines an input—for example, because `A1`
already refers to itself—hypercase records the reason in the input's packed
file, in the member `perturbation/looped/declined`, and generates no
variant.

Like [QuickCheck](https://en.wikipedia.org/wiki/QuickCheck), perturbations
expand test coverage mechanically instead of relying only on hand-written
inputs. Unlike QuickCheck's random generation, perturbations start from your
curated inputs and apply deterministic, named edits so every variant stays
reviewable in the matrix.

# Part 2: Reading the matrix

Inspecting changes across the matrix.

## 9. Reading a change

A single code change can affect hypercases across the entire corpus, and raw git
diffs sort those changes by file path rather than importance.
`hypercase report` compares two git revisions and ranks what changed: changed
outcomes first, then hypercases that disappeared, then changed files, then hypercases
that appeared. `hypercase view --base` shows the changes in the matrix.

Here we fix the bug from step 5 so `sheet.ParseTableFS` accepts negative
numbers like `-3`. In `negative.txtar`, we remove the gap. We also delete the
hypercase's `error.txt`, the member `out/parse/error.txt` of
`sheet/negative.hypercase` in the harness directory, by hand, because an
update leaves in place an output that the test no longer writes. Then we run an update and commit the
result on a branch. On the branch:

```sh
hypercase report "$(git merge-base main HEAD)" HEAD > report.html
hypercase report --format text "$(git merge-base main HEAD)" HEAD
```

The text report (`report.txt`) shows the two outcomes that changed. Before the
fix, `parse` failed on `negative`, so the input stopped at `parse` and
`evaluate` did not run. After the fix, both hypercases pass.

<!-- source: walkthrough/sheets/tutorial/step09/testdata/report.txt -->
```
outcome changed
  sheet/negative evaluate/go: stopped parse -> passed
    table.txt added
  sheet/negative parse/go: failed -> passed
    error.txt removed
    failure removed
    via/parse/cells/A1 added
```

Pass `--format markdown` to get a comment for a pull request. The
`hypercase view` and `hypercase report` tabs on the right show the same change
as HTML pages. The view labels the change to the hypercase of `parse` on `negative`
"known gap removed", and the report labels it "known gap closed".

# Part 3: More than one implementation

Testing two implementations of the same behavior.

## 10. Cross-checks

> [!NOTE]
> New names to remember:
>
> - `evaluate-iterative`, a test
> - `evaluators-agree`, a cross-check

Code often ends up with two implementations of the same behavior: a faster
rewrite next to the original, one library swapped for another, or a port to
another language.

`sheet.EvalCellsFS` sorts the cells first, so that it evaluates each formula
after the cells that formula refers to. There is now a second evaluator,
`sheet.EvalCellsIterativeFS`, which does not sort. It goes over the cells
repeatedly, and stops after a pass that evaluates no new cell. It has a test
of its own, `evaluate-iterative`.

The two evaluators should give the same outputs. A **cross-check**
(`hypercase.CrossCheck`) lets you say so: hypercase checks that the tests it
pairs commit the same files for every input.

A cross-check gives its tests by name, or by pattern, so that one cross-check
covers every pair of tests named the same way. In a pattern, `*` stands for
one or more words of a test's name. The first pattern picks the tests, and
pairs each with the test the other pattern names with the same words.

In `evaluate_test.go`, we add the cross-check `evaluators-agree`, and `init`
registers it. Its patterns pair `evaluate-iterative` with `evaluate`, and would
pair any other test whose name ends in `-iterative` with the test of the same
name without `-iterative`.

<!-- source: walkthrough/sheets/tutorial/step10/evaluate_test.go#cross-check -->
```go
var evaluatorsAgree = hypercase.CrossCheck{
	Name:        "evaluators-agree",
	Description: "Each test whose name ends in -iterative commits the same files as the test without it, for every input.",
	Tests:       []string{"*-iterative", "*"},
}
```

hypercase checks a cross-check after the hypercases have run. For each input, it
compares the files that the paired tests committed. It records, in
`checks/evaluators-agree.txt` in the harness directory, each hypercase of
`evaluate-iterative` that
agrees with the hypercase of `evaluate` on the same input. Each line names a hypercase
by its input, then `#`, then its test and the test's language.

<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step10/checks/evaluators-agree.txt -->
```
sheet/loop#evaluate-iterative/go
sheet/loop/perturbation/looped/go#evaluate-iterative/go
sheet/negative#evaluate-iterative/go
sheet/negative/perturbation/looped/go#evaluate-iterative/go
sheet/prices#evaluate-iterative/go
sheet/prices/perturbation/looped/go#evaluate-iterative/go
sheet/twice#evaluate-iterative/go
sheet/twice/perturbation/looped/go#evaluate-iterative/go
sheet/twice/variant/cycle#evaluate-iterative/go
```

In the matrix, `evaluate` and `evaluate-iterative` each show the cross-check's
name under their own name. Where the two tests committed the same files for an
input, each test's result for that input ends with an `=`.

## 11. When the implementations disagree

A cross-check fails when its tests commit different files for some input. To
show this, `differs_test.go` copies the toy into a temporary directory and
adds a bug to the second evaluator: for a sheet with a cycle, it reports every
cell it could not evaluate, instead of only the cells on the cycle.

A normal run in the copy fails two `evaluate-iterative` hypercases, because the
error each one gets no longer matches its committed `error.txt`.

<!-- source: walkthrough/sheets/tutorial/step11/testdata/differs-run.txt -->
```
sheet/loop/perturbation/looped/go: The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.
    evaluate-iterative: Evaluates every cell of the sheet with the second evaluator, which goes over the cells repeatedly.
    perturbation/looped/out/evaluate-iterative/error.txt differs (-golden +got):
    - A1 -> A1: cycle
    + A1 -> B1 -> A1: cycle
    If the change is intended, run SHEETS_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.
sheet/prices/perturbation/looped/go: The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.
    evaluate-iterative: Evaluates every cell of the sheet with the second evaluator, which goes over the cells repeatedly.
    perturbation/looped/out/evaluate-iterative/error.txt differs (-golden +got):
    - A1 -> A1: cycle
    + A1 -> A2 -> A1: cycle
    If the change is intended, run SHEETS_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.
```

An update rewrites those two files to match the buggy evaluator. The
cross-check then fails the update, and its message shows each file that
differs between the two tests. (The first line is a note that hypercase prints
during every update of the package that registers `hypercase.RootPackage()`.)

<!-- source: walkthrough/sheets/tutorial/step11/testdata/differs-update.txt -->
```
The root-package check for the corpus root tutorial/step11 runs in normal runs, so it runs after the update: go test ./...
the cross-check evaluators-agree fails: evaluate-iterative and evaluate don't give the same files for 2 of the 9 inputs they have hypercases of.
    sheet/loop/perturbation/looped/go: error.txt differs (-evaluate-iterative +evaluate):
    - A1 -> B1 -> A1: cycle
    + A1 -> A1: cycle
    sheet/prices/perturbation/looped/go: error.txt differs (-evaluate-iterative +evaluate):
    - A1 -> A2 -> A1: cycle
    + A1 -> A1: cycle
    Fix the code so that the tests agree, or change the cross-check.
    An update writes no findings.
```

Each test's committed outputs catch a change in that test's own behavior. The
cross-check catches an update that would commit different outputs for the two
tests. In the matrix, where the two tests differ for an input, each test's
result for that input ends with a `≠`.
