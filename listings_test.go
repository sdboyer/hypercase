package hypercase_test

import (
	"errors"
	"fmt"
	"io/fs"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	intwalk "github.com/sdboyer/hypercase/internal/walk"
)

// The listings of hypercase's own corpus: a corpus's directory, and the
// suite that lists its inputs, as every reader of a corpus lists them.

// A CorpusDir is a corpus's directory, under the input view's one tree,
// dir/: its entries, files and directories.
type CorpusDir struct{ fs.FS }

var corpusDirFormat = decl.Format[CorpusDir]{
	Dir:         "listings",
	Description: "A corpus's directory, under in/dir/: its entries, the archives and whatever else a person or a program leaves beside them, files and directories.",
}

var listingSuite = hypercase.Suite[CorpusDir]{
	Name:        "listing",
	Description: "Lists the inputs of the corpus's directory with walk.Inputs, the one listing every reader of a corpus shares, as a normal run lists them and as an update does, while other packages' writes may be in flight.",
	Outputs: []decl.Output{
		{Pattern: "listing.txt", Description: "The inputs listed, by name and path, outside an update and during one; or the refusal of the first entry that is no input, with its fix.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in CorpusDir) {
		var b strings.Builder
		for _, l := range []struct {
			when     string
			inFlight bool
		}{{"outside an update", false}, {"during an update", true}} {
			fmt.Fprintf(&b, "%s:\n", l.when)
			inputs, err := intwalk.Inputs(in, "dir", l.inFlight)
			var e *intwalk.EntryError
			switch {
			case errors.As(err, &e):
				fmt.Fprintf(&b, "  refused: %s\n", strings.ReplaceAll(e.Message(e.Path), "\n", "\n  "))
			case err != nil:
				t.Fatalf("listing dir/: %v", err)
			case len(inputs) == 0:
				b.WriteString("  no input\n")
			}
			for _, i := range inputs {
				fmt.Fprintf(&b, "  %s, at %s\n", i.Name, i.Path)
			}
		}
		t.WriteFile("listing.txt", []byte(b.String()))
	},
}
