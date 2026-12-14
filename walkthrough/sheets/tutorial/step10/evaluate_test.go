package step10

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"path"
	"slices"
	"strings"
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
		hypercase.Root("tutorial/step10"),
		hypercase.RootPackage(),
		circular,
		sheetType,
		cellsType,
		hypercase.Own(parse, looped),
		evaluate,
		byPasses,
		hypercase.Own(agree),
	)
}

// doc:begin suites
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

// doc:end suites

// doc:begin claim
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

// doc:end claim

func TestCorpus(t *testing.T) { hypercase.Test(t) }
