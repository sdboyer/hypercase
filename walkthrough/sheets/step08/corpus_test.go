// walkthrough/sheets/step08/corpus_test.go
package step08

import (
	"bytes"
	"fmt"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step08/sheetcorpus"
)

// doc:begin evaluate
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step08"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetFormat,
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

// doc:end evaluate

// doc:begin codes
var codes = hypercase.Check{
	Name:        "codes",
	Description: "Every code the formula evaluator defines is the code of some hypercase's error.",
	Run: func(hypercases []hypercase.Hypercase) ([]string, error) {
		seen := map[string]bool{}
		for _, c := range hypercases {
			for _, code := range c.Outcome.Codes { // empty unless the hypercase's test wrote an error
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
			return nil, fmt.Errorf("no hypercase's error has %s", strings.Join(missing, ", "))
		}
		return found, nil
	},
}

// doc:end codes

func TestCorpus(t *testing.T) { hypercase.Test(t) }
