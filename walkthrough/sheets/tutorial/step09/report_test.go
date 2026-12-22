package step09

import (
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

// step is this corpus root and the branch change that closes the gap on
// negative's parse case.
var step = reporttest.Step{
	Dir:       "tutorial/step09",
	UpdateVar: tutorial.Project.UpdateVar,
	Read: []string{
		"tutorial/step09/testdata/hypercase.json",
		":(glob)tutorial/step09/*_test.go",
		":(glob)tutorial/step09/testdata/*/*.txtar",
	},
	Packages: "./tutorial/step09",
	Change: []reporttest.Edit{
		{
			Path: "sheet/sheet.go",
			Old:  "\tcase toks[0].kind != tNumber:\n",
			New: "\tcase len(toks) == 2 && toks[0].text == \"-\" && toks[1].kind == tNumber:\n" +
				"\t\tc.value, bad = parseNumber(\"-\" + toks[1].text)\n" +
				"\tcase toks[0].kind != tNumber:\n",
		},
		{
			Path: "tutorial/step09/testdata/sheet/negative.txtar",
			Old:  "-- gaps --\nparse/go A negative number is valid, and parses as a number. Waits on sheets#3.\n",
		},
		{
			Path: "tutorial/step09/testdata/sheet/negative.txtar",
			Old:  "-- out/parse/go/error.txt --\nparse: A1: unexpected \"-\"\n-- out/parse/go/failure --\ncan't parse the sheet: parse: A1: unexpected \"-\"\n",
		},
	},
}

// TestReport runs hypercase report over the change, as reporttest.Step's
// Report describes.
func TestReport(t *testing.T) { step.Report(t) }

// TestCommit: a commit contains go.mod, the registry, its package's
// _test.go files and the archives, and none of the rest of the toy: its
// other Go source and the report's own goldens.
func TestCommit(t *testing.T) {
	step.Commit(t, []string{
		"go.mod",
		"sheet/sheet.go",
		"tutorial/step09/evaluate_test.go",
		"tutorial/step09/testdata/hypercase.json",
		"tutorial/step09/testdata/report.txt",
		"tutorial/step09/testdata/sheet/negative.txtar",
	}, "go.mod\ntutorial/step09/evaluate_test.go\ntutorial/step09/testdata/hypercase.json\ntutorial/step09/testdata/sheet/negative.txtar\n")
}
