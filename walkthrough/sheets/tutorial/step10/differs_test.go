package step10

import (
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

// step is this corpus root.
var step = reporttest.Step{
	Dir:       "tutorial/step10",
	UpdateVar: tutorial.Project.UpdateVar,
	Packages:  "./tutorial/step10",
}

// TestDiffers: with the second evaluator reporting every cell it can't
// compute as the cycle, where the first reports the cells on the cycle, the
// cases of evaluate fail whose sheets have a cell off the cycle that refers
// to one on it, each with both evaluators' error.txt. testdata/differs.txt
// is what the run reports.
func TestDiffers(t *testing.T) {
	step.Fails(t, "testdata/differs.txt", []reporttest.Edit{{
		Path: "sheet/passes.go",
		Old:  "\treturn nil, cycleError(walk[slices.Index(walk, c):])\n",
		New:  "\treturn nil, cycleError(slices.DeleteFunc(slices.Clone(p.cells), func(c *cell) bool { return valued(c.name) }))\n",
	}})
}
