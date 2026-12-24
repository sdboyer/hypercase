package main

import (
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
)

// The sheets fixture: a module whose corpus root is step09, with three
// packages over it, as the walkthrough's sheets toy has, and the change of
// the walkthrough's report: the archive ratio added, and a cycle worded
// cycle: A1 -> B1 -> A1. It adds what the walkthrough's sample leaves out:
// a case whose outcome changes alone, one whose outcome and files change
// together, an archive removed, and a hand-written variant whose cases
// panicked and were skipped, so the matrix shows every state; and the
// toy's corpus check codes, whose findings gain the code the changed
// division reaches. Its one Go source is an empty _test.go file in each
// package with a registry: the report reads registries, archives and
// findings files, and refuses a registry whose package has no tests.

const sheetsLink = "https://example.com/sheets/issues/$1"

// sheetsRegistries returns the fixture's go.mod and registries, with
// link as its issue link pattern's URL, and the findings of its corpus
// check codes.
func sheetsRegistries(link, codes string) map[string]string {
	links := []registry.IssueLink{{Pattern: `sheets#(\d+)`, URL: link}}
	flaws := []registry.Flaw{
		{Name: "circular", Description: "Some cell's formula refers back to itself, directly or through other cells."},
		{Name: "dangling", Description: "Some formula refers to a cell the sheet doesn't have."},
		{Name: "malformed", Description: "Some cell holds neither a number nor a formula."},
	}
	sheet := registry.Type{Dir: "sheet", Description: "A sheet: one file per cell, under sheet/, named for the cell.", Type: registry.TypeName{Name: "Sheet", Path: "example.com/sheets/sheetcorpus.Sheet"}}
	looped := registry.Perturbation{Name: "looped", Description: "Makes A1 refer to itself, so the sheet has a cycle.", Gives: []string{"circular"}}
	sheet.Perturbations = []registry.Perturbation{looped}
	owner := sheet
	looped.Owned = true
	owner.Perturbations = []registry.Perturbation{looped}
	parsed := registry.TypeName{Name: "Parsed", Path: "*example.com/sheets/sheet.Parsed"}
	graph := registry.TypeName{Name: "Graph", Path: "*example.com/sheets/sheet.Graph"}
	corpora := []string{"sheet"}
	// path is a test's path from the sheet, through converters.
	path := func(converters ...string) []registry.Path {
		return []registry.Path{{Corpus: "sheet", Converters: converters}}
	}
	errorTxt := []registry.Output{{Pattern: "error.txt", Description: "The error, and each line it points at.", Inputs: registry.InputsPositions}}
	parse := registry.Converter{Name: "parse", Description: "Parses every cell.", Input: sheet.Type, Product: parsed, Owned: true, Corpora: corpora, Paths: path(), Outputs: errorTxt}
	resolve := registry.Converter{Name: "resolve", Description: "Orders the cells so that each comes after the cells it refers to.", Input: parsed, Product: graph, Owned: true, Corpora: corpora, Paths: path("parse"), Outputs: errorTxt}
	used := parse
	used.Owned = false
	suite := func(name, desc string, consumes registry.TypeName, paths []registry.Path, output registry.Output) registry.Suite {
		return registry.Suite{Name: name, Description: desc, Consumes: consumes, Corpora: corpora, Paths: paths, Probe: new(false),
			Outputs: []registry.Output{output}}
	}
	evaluate := suite("evaluate", "Evaluates every cell of the sheet.", graph, path("resolve", "parse"),
		registry.Output{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: registry.InputsFunc})
	evaluate.Classifier = &registry.Classifier{Name: "div-zero", Description: "Adds div-zero when some cell divides by zero."}
	// format has a probe, as the walkthrough's does, which skips the
	// fixture's sheets with no formulas.
	format := suite("format", "Prints each formula back in canonical form.", parsed, path("parse"),
		registry.Output{Pattern: "formulas.txt", Description: "Each formula, in canonical form, one per line.", Inputs: registry.InputsFunc})
	format.Probe = new(true)
	return map[string]string{
		"go.mod":                  "module example.com/sheets\n\ngo 1.27\n",
		"step09/x_test.go":        "package step09\n",
		"step09/format/x_test.go": "package format\n",
		"step09/cli/x_test.go":    "package cli\n",
		"step09/testdata/hypercase.json": regAt("step09", registry.Registry{
			Lang:      lang.Go,
			UpdateVar: "SHEETS_UPDATE_GOLDEN", CorpusRoot: mustRoot("step09"), RootPackage: true, Codes: true, Positions: true,
			IssueLinks: links, Flaws: flaws, Types: []registry.Type{owner},
			Converters: []registry.Converter{parse, resolve},
			Suites:     []registry.Suite{evaluate},
			Checks:     []registry.Check{{Name: "codes", Description: "Every code the formula evaluator defines is the code of some case's error."}},
		}),
		"step09/testdata/checks/codes.txt": codes,
		"step09/format/testdata/hypercase.json": regAt("step09/format", registry.Registry{
			Lang:      lang.Go,
			UpdateVar: "SHEETS_UPDATE_GOLDEN", CorpusRoot: mustRoot("step09"), Codes: true, Positions: true, IssueLinks: links, Flaws: flaws, Types: []registry.Type{sheet},
			Converters: []registry.Converter{used},
			Suites:     []registry.Suite{format},
		}),
		"step09/cli/testdata/hypercase.json": regAt("step09/cli", registry.Registry{
			Lang:      lang.Go,
			UpdateVar: "SHEETS_UPDATE_GOLDEN", CorpusRoot: mustRoot("step09"), Codes: true, Positions: true, IssueLinks: links, Flaws: flaws, Types: []registry.Type{sheet},
			Suites: []registry.Suite{suite("calc", "Runs the calc command on the sheet; see sheets#12.", sheet.Type, path(),
				registry.Output{Pattern: "stdout.txt", Description: "What calc prints: each cell's value, as one CSV line.", Inputs: registry.InputsAll})},
		}),
	}
}

const sheetDir = "step09/testdata/sheet/"

// sheets makes the fixture, each archive with the inputs files of mapped,
// and returns the repository and its two commits.
func sheets(t testing.TB) (g *gittest.Repo, a, b string) {
	g = gittest.New(t)
	files := sheetsRegistries("https://old.example.com/$1", "S101\nS201\n")
	for name, data := range map[string]string{
		"loop.txtar":     loopA,
		"twice.txtar":    twiceA,
		"negative.txtar": negative,
		"div.txtar":      divA,
		"blank.txtar":    blank,
	} {
		files[sheetDir+name] = mapped(data)
	}
	g.Write(files)
	a = g.Commit("a")

	files = sheetsRegistries(sheetsLink, "S101\nS201\nS202\n")
	for name, data := range map[string]string{
		"loop.txtar":  loopB,
		"twice.txtar": twiceB,
		"div.txtar":   divB,
		"ratio.txtar": ratio,
	} {
		files[sheetDir+name] = mapped(data)
	}
	g.Write(files)
	g.Remove(sheetDir + "blank.txtar")
	b = g.Commit("b")
	return g, a, b
}

const loopA = `A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- out/calc/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/calc/go/outcome --
passed
codes S201
-- out/evaluate/go/outcome --
stopped resolve
-- out/format/go/formulas.txt --
A1 =B1
B1 =A1
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/resolve/go/outcome --
passed
codes S201
`

const loopB = `A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- out/calc/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/calc/go/outcome --
passed
codes S201
-- out/evaluate/go/outcome --
stopped resolve
-- out/format/go/formulas.txt --
A1 =B1
B1 =A1
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/resolve/go/outcome --
passed
codes S201
`

const twiceHead = `A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- gaps --
perturbation/looped/go format/go Prints the reference to itself as =A1. Waits on sheets#7.
-- out/calc/go/outcome --
passed
-- out/calc/go/stdout.txt --
6,3
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 6
B1 3
-- out/format/go/formulas.txt --
A1 =B1 * 2
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/outcome --
passed
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
`

const twiceTail = `-- variant/cycle/out/evaluate/go/outcome --
stopped resolve
-- variant/cycle/out/format/go/formulas.txt --
A1 =B1 * 2
B1 =A1
-- variant/cycle/out/format/go/outcome --
passed
-- variant/cycle/out/parse/go/outcome --
passed
-- perturbation/looped/go/in/sheet/A1 --
=A1
-- perturbation/looped/go/out/format/go/formulas.txt --
A1 = A1
-- perturbation/looped/go/out/format/go/outcome --
passed
-- perturbation/looped/go/out/resolve/go/outcome --
passed
codes S201
-- perturbation/looped/go/out/resolve/go/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
`

const twiceA = twiceHead + `-- variant/cycle/out/calc/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/calc/go/outcome --
passed
codes S201
` + twiceTail + `-- variant/cycle/out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/resolve/go/outcome --
passed
codes S201
`

const twiceB = twiceHead + `-- variant/cycle/out/calc/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/calc/go/outcome --
passed
codes S201
` + twiceTail + `-- variant/cycle/out/resolve/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/resolve/go/outcome --
passed
codes S201
`

// negative's evaluate is a known gap; its calc gap marks a case
// with no files.
const negative = `A1 is a negative number, which sheets#3 is about.
-- in/sheet/A1 --
-3
-- gaps --
evaluate/go A negative number is valid, and evaluates to itself. Waits on sheets#3.
calc/go A negative number is valid. Waits on sheets#3.
-- out/evaluate/go/error.txt --
A1: unexpected "-"
-- out/evaluate/go/outcome --
failed
codes S101
-- variant/positive/about --
A1 is 3, which every test reads.
-- variant/positive/in/sheet/A1 --
3
-- variant/positive/out/calc/go/error.txt --
runtime error: index out of range [1] with length 1
-- variant/positive/out/calc/go/outcome --
panicked
-- variant/positive/out/evaluate/go/outcome --
passed
-- variant/positive/out/evaluate/go/values.txt --
A1 3
-- variant/positive/out/format/go/outcome --
skipped no formulas
`

const divA = `C1 divides A1 by B1, which is zero.
-- in/sheet/A1 --
1
-- in/sheet/B1 --
0
-- in/sheet/C1 --
=A1/B1
-- out/calc/go/outcome --
passed
-- out/calc/go/stdout.txt --
1,0,#DIV/0!
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 1
B1 0
C1 #DIV/0!
`

const divB = `C1 divides A1 by B1, which is zero.
-- in/sheet/A1 --
1
-- in/sheet/B1 --
0
-- in/sheet/C1 --
=A1/B1
-- out/calc/go/error.txt --
C1: division by zero
-- out/calc/go/outcome --
passed
codes S202
-- out/evaluate/go/outcome --
passed div-zero
-- out/evaluate/go/values.txt --
A1 1
B1 0
C1 #DIV/0!
`

const blank = `A1 is empty.
-- in/sheet/A1 --
-- out/format/go/outcome --
skipped no formulas
-- out/parse/go/outcome --
passed
`

const ratio = `A1 over B1, a ratio <1.
-- in/sheet/A1 --
=B1/C1
-- in/sheet/B1 --
1
-- in/sheet/C1 --
4
-- out/calc/go/outcome --
passed
-- out/calc/go/stdout.txt --
0.25,1,4
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 0.25
B1 1
C1 4
-- out/format/go/formulas.txt --
A1 =B1 / C1
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/outcome --
passed
`
