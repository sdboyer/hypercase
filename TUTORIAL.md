# Tutorial

This tutorial takes one Go test from a table test to hypercase in ten steps.
Part 1 builds the test matrix. Part 2 inspects changes, as a developer might
when reviewing a PR. Part 3 tests a second implementation with the same
matrix.

Test suites written with AI quickly outgrow what a person can read test by
test. hypercase adds structure so you can see the whole suite at once. To do
this, you only need to learn a handful of names that each project defines for
its own suite; each relevant step lists those important names at the top.

The system under test is `walkthrough/sheets/sheet`, a toy spreadsheet package.
A sheet is a fixed-width ASCII table holding numbers or formulas:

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

We start with a plain Go table test in `evaluate_test.go`. Each row holds an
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
> - `sheet`, an input type
> - `evaluate`, a test

Keeping inputs in Go code and expected outputs in separate files splits each
test case across two places and requires editing Go code to add a new input.
hypercase stores each **input** alongside its outputs in a single
[txtar](https://pkg.go.dev/golang.org/x/tools/txtar) file:

- A header comment describing the input.
- `in/` sections holding the input files.
- `out/` sections holding the expected outputs.

The files under `testdata/sheet/` form the **corpus** `sheet`.

The table loop becomes a hypercase **test** (`hypercase.Suite`), which runs on
every input in its corpus. Running one input through one test is a **case**.
The test receives the input as an `fs.FS` and a `*hypercase.T`, which wraps
`testing.TB` and writes output files under `out/evaluate/`. See
`evaluate_test.go`:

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

// Runs every case registered in this package.
func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

In `twice.txtar`, the comment and `in/` section are written by
hand, and hypercase writes the `out/` sections:

<!-- source: walkthrough/sheets/tutorial/step03/testdata/sheet/twice.txtar -->
```
A1 is twice B1.
-- in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
-- out/evaluate/inputs --
table.txt
  all inputs
-- out/evaluate/outcome --
passed
-- out/evaluate/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
```

`table.txt` is the expected output, `outcome` records whether the case passed,
and `inputs` records each output's declared inputs. hypercase also writes
`hypercase.json` with everything the package registered.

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
-- out/evaluate/error.txt --
A1 -> B1 -> A1: cycle
-- out/evaluate/inputs --
error.txt
  all inputs
-- out/evaluate/outcome --
passed
reads circular
```

A test checks for flaws it expects with `t.Has`. In `evaluate_test.go`,
`evaluate` registers `circular`, declares `error.txt`, and passes when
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
			// Records the error message in out/evaluate/error.txt.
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

The `reads` line in `outcome` records which flaws the test checked.

## 5. Gaps

Sometimes you find a bug in the system under test and want to commit a
reproducing input before fixing it, without breaking CI or hiding the bug
behind a skip. A **gap** lets you commit that failing case by adding a `gaps`
section naming the test, what the right behavior is, and the tracking issue.
hypercase records the test's current outputs along with its failure message in
`out/<test>/failure`.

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
evaluate A negative number is valid, and evaluates to itself. Waits on sheets#3.
-- out/evaluate/error.txt --
A1: unexpected "-"
-- out/evaluate/failure --
can't evaluate the sheet: A1: unexpected "-"
-- out/evaluate/inputs --
error.txt
  all inputs
-- out/evaluate/outcome --
failed
reads circular
```

As long as `evaluate` keeps failing with the exact same outputs and `failure`
message, the test run passes. If the outputs or `failure` message change, or
once the bug is fixed and `evaluate` passes, hypercase fails the run so you
review the change or remove the gap.

## 6. Converters

> [!NOTE]
> New names to remember:
>
> - `parse`, a converter
> - `cells`, an input type

Until now, `evaluate` has done two jobs at once: parsing the ASCII table and
evaluating its formulas. Because both live in one test, an input that exposes
a parse bug (`negative.txtar`) shows up as an `evaluate` failure. A
**converter** splits that upstream step into its own test: it converts one
input type into another and passes the result to downstream tests. Converters
do not have to produce readable files, though writing them here lets you
inspect the intermediate output.

To split parsing out of `evaluate`, we add `parse_test.go`. It defines typed
inputs `Sheet` and `Cells` and adds a `parse` converter that turns a `Sheet`
into one file per cell under `via/parse/cells/`.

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

// Wrapping fs.FS in distinct types lets hypercase wire converters to tests.
type Sheet struct{ fs.FS }
type Cells struct{ fs.FS }

var sheetType = decl.Type[Sheet]{
	Dir:         "sheet",
	Description: "A spreadsheet as a fixed-width ASCII table in in/sheet/table.txt.",
}

var cellsType = decl.Type[Cells]{
	Dir:         "cells",
	Description: "Parsed spreadsheet cells, one file per cell under cells/.",
}

var parser = jenny.For[Sheet]().New("parse", func(in Sheet) (jenny.Files, error) {
	return tutorial.Files(sheet.ParseTableFS(in))
})

var parse = hypercase.FileLift[Sheet, Cells]{
	Name:        "parse",
	Description: "Parses the ASCII table into one file per non-empty cell.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "Why the sheet can't be parsed.", Inputs: decl.AllInputs},
	},
	// Product declares the files this converter passes to downstream tests.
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
`sheetType`, `cellsType`, and `parse`.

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
		sheetType,
		cellsType,
		// Own registers parse so this package runs and records its cases.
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

On a valid input like `twice.txtar`, `parse` writes one file per cell under
`via/parse/cells/`, and `evaluate` runs on those files.

<!-- sections: walkthrough/sheets/tutorial/step06/testdata/sheet/twice.txtar via/parse/ out/evaluate/table.txt -->
```
-- via/parse/cells/A1 --
=B1*2
-- via/parse/cells/B1 --
3
-- out/evaluate/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
```

On `negative.txtar`, `parse` fails and produces no cell files, so `evaluate`
never runs; its outcome records `stopped parse` to show which upstream
converter blocked it. Because parsing is now its own test, the gap moves from
`evaluate` to `parse`.

<!-- source: walkthrough/sheets/tutorial/step06/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | -3      |         |
2 |         |         |
-- gaps --
parse A negative number is valid, and parses as a number. Waits on sheets#3.
-- out/evaluate/outcome --
stopped parse
-- out/parse/error.txt --
parse: A1: unexpected "-"
-- out/parse/failure --
can't parse the sheet: parse: A1: unexpected "-"
-- out/parse/inputs --
error.txt
  all inputs
-- out/parse/outcome --
failed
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
recording its outputs alongside the base input. In the matrix, `twice` now
shows 2 cases per column and expands to show the base input alongside `cycle`.

## 8. Perturbations

Hand-written variants work for one-off edits, but repeating the same edit by
hand across every input does not scale. A **perturbation** generates a variant
for every input of an input type using one mechanical transformation.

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

In `parse_test.go`, `sheetType` attaches `looped` to `Sheet`.

<!-- source: walkthrough/sheets/tutorial/step08/parse_test.go#type -->
```go
var sheetType = decl.Type[Sheet]{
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
		sheetType,
		cellsType,
		hypercase.Own(parse, looped),
		evaluate,
	)
}
```

hypercase generates a `looped` variant for every `sheet` input, such as
`twice.txtar`, and runs `parse` and `evaluate` on it just like a hand-written
variant.

<!-- sections: walkthrough/sheets/tutorial/step08/testdata/sheet/twice.txtar perturbation/looped/in/ perturbation/looped/out/evaluate/error.txt -->
```
-- perturbation/looped/in/sheet/table.txt --
  |    A    |    B    |
--+---------+---------+
1 | =A1     | 3       |
2 |         |         |
-- perturbation/looped/out/evaluate/error.txt --
A1 -> A1: cycle
```

If a perturbation's `Probe` declines an input—for example, `A1` already refers
to itself—hypercase records the reason and skips generating a variant.

Like [QuickCheck](https://en.wikipedia.org/wiki/QuickCheck), perturbations
expand test coverage mechanically instead of relying only on hand-written
cases. Unlike QuickCheck's random generation, perturbations start from your
curated inputs and apply deterministic, named edits so every variant stays
reviewable in the matrix.

# Part 2: Reading the matrix

Inspecting changes across the matrix.

## 9. Reading a change

A single code change can affect cases across the entire corpus, and raw git
diffs sort those changes by file path rather than importance. `hypercase view
--base` and `hypercase report` compare two git revisions and rank what
changed: outcome changes first, then added or removed cases, then output-only
diffs.

Here we fix the bug from step 5 so `sheet.ParseTableFS` accepts negative
numbers like `-3`, and remove the gap from `negative.txtar`. On the branch:

```sh
hypercase report "$(git merge-base main HEAD)" HEAD > report.html
hypercase report --format text "$(git merge-base main HEAD)" HEAD
```

The text report (`report.txt`) shows the closed gap and the downstream case
that unblocked.

<!-- source: walkthrough/sheets/tutorial/step09/testdata/report.txt -->
```
outcome changed
  sheet/negative evaluate: stopped parse -> passed; reads circular
    table.txt added
  sheet/negative parse: failed -> passed
    error.txt removed
    failure removed
    via/parse/cells/A1 added
```

Pass `--format markdown` for a pull-request comment, or open the HTML
`hypercase view` and `hypercase report` tabs on the right to inspect the same
change interactively—including the closed gap under `parse`.

# Part 3: More than one implementation

One behavior, implemented twice.

## 10. A second implementation

> [!NOTE]
> New names to remember:
>
> - `by-passes`, a test

Sooner or later some part of the code gets a second implementation: a rewrite
for speed, one library swapped for another, a port to another language. The
two must behave the same.

`sheet.EvalCellsByPassesFS` is a second evaluator. `sheet.EvalCellsFS` first
orders the sheet so that each formula comes after the ones it refers to. The
second evaluator orders nothing: each pass computes the formulas whose
references already have values, until a pass computes none.

The second evaluator gets a test of its own, `by-passes`. In
`evaluate_test.go`, the body of `evaluate`'s `Run` moves into `evaluateWith`,
which takes the evaluator to test, and `by-passes` shares it, along with
`evaluate`'s output declarations.

<!-- source: walkthrough/sheets/tutorial/step10/evaluate_test.go#suites -->
```go
var evaluate = hypercase.Suite[Cells]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "table.txt", Description: "The evaluated sheet as a fixed-width ASCII table.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.AllInputs},
	},
	Run: evaluateWith(sheet.EvalCellsFS),
}

var byPasses = hypercase.Suite[Cells]{
	Name:        "by-passes",
	Description: "Evaluates every cell of the sheet in passes, each computing the cells whose references have values.",
	Outputs:     evaluate.Outputs,
	Run:         evaluateWith(sheet.EvalCellsByPassesFS),
}

// evaluateWith is the test of one evaluator.
func evaluateWith(eval func(fs.FS) ([]byte, error)) func(t *hypercase.T, in Cells) {
	return func(t *hypercase.T, in Cells) {
		out, err := eval(in)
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
	}
}
```

Every input now has a case under each test, and each test commits its own
outputs, side by side in the input's archive.

<!-- sections: walkthrough/sheets/tutorial/step10/testdata/sheet/loop.txtar out/evaluate/ out/by-passes/ -->
```
-- out/by-passes/error.txt --
A1 -> B1 -> A1: cycle
-- out/by-passes/inputs --
error.txt
  all inputs
-- out/by-passes/outcome --
passed
reads circular
-- out/evaluate/error.txt --
A1 -> B1 -> A1: cycle
-- out/evaluate/inputs --
error.txt
  all inputs
-- out/evaluate/outcome --
passed
reads circular
```

So far nothing says the two must agree. A **corpus check** reads every
committed case, and asserts something about them together. `evaluators-agree`
pairs the two tests' cases by input, and fails where a pair's files differ, or
where an input has a case under only one of the two.

<!-- source: walkthrough/sheets/tutorial/step10/evaluate_test.go#claim -->
```go
var agree = hypercase.Check{
	Name:        "evaluators-agree",
	Description: "evaluate and by-passes commit the same files for every input.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		// Each input's committed files, under each of the two tests.
		files := map[string]map[string]map[string][]byte{}
		for _, c := range cases {
			if c.Test != evaluate.Name && c.Test != byPasses.Name {
				continue
			}
			input := path.Join(c.Type, c.Archive, c.Input)
			if files[input] == nil {
				files[input] = map[string]map[string][]byte{}
			}
			files[input][c.Test] = c.Files
		}
		var agree, differ []string
		for _, input := range slices.Sorted(maps.Keys(files)) {
			a, ok := files[input][evaluate.Name]
			b, also := files[input][byPasses.Name]
			switch {
			case !ok || !also:
				differ = append(differ, input+": one of the two has no case")
			case maps.EqualFunc(a, b, bytes.Equal):
				agree = append(agree, input)
			default:
				for _, name := range slices.Sorted(maps.Keys(a)) {
					if !bytes.Equal(a[name], b[name]) {
						differ = append(differ, fmt.Sprintf("%s: %s is %q under evaluate, and %q under by-passes", input, name, a[name], b[name]))
					}
				}
				for _, name := range slices.Sorted(maps.Keys(b)) {
					if _, ok := a[name]; !ok {
						differ = append(differ, fmt.Sprintf("%s: %s is %q under by-passes, and evaluate has none", input, name, b[name]))
					}
				}
			}
		}
		if len(differ) > 0 {
			return nil, errors.New(strings.Join(differ, "\n"))
		}
		return agree, nil
	},
}
```

The check's findings are the inputs the two agree on. Like a case's outputs,
they are committed, in `testdata/checks/evaluators-agree.txt`, and a run
compares them.

<!-- source: walkthrough/sheets/tutorial/step10/testdata/checks/evaluators-agree.txt -->
```
sheet/loop
sheet/loop/perturbation/looped
sheet/negative
sheet/negative/perturbation/looped
sheet/prices
sheet/prices/perturbation/looped
sheet/twice
sheet/twice/perturbation/looped
sheet/twice/variant/cycle
```

Suppose the second evaluator reported every cell it couldn't compute as the
cycle, where the first reports only the cells on it. `TestDiffers`, in
`differs_test.go`, makes that change in a scratch copy of the toy. A normal run
fails two of `by-passes`'s own cases, whose `error.txt` is no longer what the
test committed:

<!-- source: walkthrough/sheets/tutorial/step10/testdata/differs-run.txt -->
```
sheet/loop/perturbation/looped: The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.
    by-passes: Evaluates every cell of the sheet in passes, each computing the cells whose references have values.
    perturbation/looped/out/by-passes/error.txt differs (-golden +got):
    - A1 -> A1: cycle
    + A1 -> B1 -> A1: cycle
    If the change is intended, run SHEETS_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.
sheet/prices/perturbation/looped: The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.
    by-passes: Evaluates every cell of the sheet in passes, each computing the cells whose references have values.
    perturbation/looped/out/by-passes/error.txt differs (-golden +got):
    - A1 -> A1: cycle
    + A1 -> A2 -> A1: cycle
    If the change is intended, run SHEETS_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.
```

No hand-written input caught it. The `looped` perturbation from step 8 made
both inputs that did. In `prices`, `A2` adds `A1` and `B1`, so once `A1` refers
to itself `A2` can't be computed either, though it is on no cycle.

An update would rewrite those two files, and each test's own cases would pass
again. The check is what stops that: the update fails, and names each input
the two tests now differ on.

<!-- source: walkthrough/sheets/tutorial/step10/testdata/differs-update.txt -->
```
The root-package check for the corpus root tutorial/step10 runs in normal runs, so it runs after the update: go test ./...
the corpus check evaluators-agree fails: sheet/loop/perturbation/looped: error.txt is "A1 -> A1: cycle\n" under evaluate, and "A1 -> B1 -> A1: cycle\n" under by-passes
    sheet/prices/perturbation/looped: error.txt is "A1 -> A1: cycle\n" under evaluate, and "A1 -> A2 -> A1: cycle\n" under by-passes
    The cases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.
```

Each test's committed files catch a change in its own behavior. The check
catches the two drifting apart, whichever of them moved.
