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
