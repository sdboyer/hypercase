package hypercase_test

import (
	"fmt"
	"io/fs"
	"strconv"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
)

// The names of hypercase's own corpus: lists of the names an archive's
// parts have, and the suite that takes each apart with its one parser.

// A NameLists is lists of names, under the input view's one tree, names/:
// sections, the names of an archive's sections; inputs, the names of an
// archive's inputs; tests, the tests a hypercase names; and addresses, the
// addresses of hypercases. Each line of a list is one name, as a Go string
// literal.
type NameLists struct{ fs.FS }

var nameListsFormat = decl.Format[NameLists]{
	Dir:         "names",
	Description: "Lists of the names an archive's parts have, under in/names/, one name a line, each a Go string literal: sections, the names of sections; inputs, the names of inputs within an archive; tests, the tests a hypercase names, each a test's name and a language; and addresses, the addresses of hypercases.",
}

// nameList is a list of a NameLists, and the parser of its names: what it
// records of a name it takes, and whether the name it writes back is the
// one it took, or why it refuses the name.
type nameList struct {
	file  string
	parse func(name string) (lines []string, back string, err error)
}

var nameLists = []nameList{
	{"sections", func(name string) ([]string, string, error) {
		m, err := archive.ParseMember(name)
		if err != nil {
			return nil, "", err
		}
		lines := []string{"input: " + inputWords(m.Input()), "top: " + m.Top()}
		if !m.Test().IsZero() {
			lines = append(lines, "test: "+m.Test().Name(), "lang: "+m.Test().Lang())
		}
		if m.Path() != "" {
			lines = append(lines, "path: "+m.Path())
		}
		if m.HandWritten() {
			lines = append(lines, "hand-written")
		} else {
			lines = append(lines, "update-written")
		}
		return lines, m.String(), nil
	}},
	{"inputs", func(name string) ([]string, string, error) {
		id, err := archive.ParseInput(name)
		if err != nil {
			return nil, "", err
		}
		return []string{"input: " + inputWords(id), "prefix: " + strconv.Quote(id.Prefix())}, id.String(), nil
	}},
	{"tests", func(name string) ([]string, string, error) {
		t, err := archive.ParseTestID(name)
		if err != nil {
			return nil, "", err
		}
		return []string{"name: " + t.Name(), "lang: " + t.Lang()}, t.String(), nil
	}},
	{"addresses", func(name string) ([]string, string, error) {
		c, err := archive.ParseHypercaseID(name)
		if err != nil {
			return nil, "", err
		}
		lines := []string{"corpus: " + c.Corpus(), "archive: " + c.Archive(), "input: " + inputWords(c.Input())}
		if !c.Test().IsZero() {
			lines = append(lines, "test: "+c.Test().Name(), "lang: "+c.Test().Lang())
		}
		return lines, c.String(), nil
	}},
}

// inputWords says which input id names.
func inputWords(id archive.InputID) string {
	switch {
	case id.IsBase():
		return "the base"
	case id.Kind() == archive.Perturbation:
		return fmt.Sprintf("the %s %s, made by the %s hypercase", id.Kind(), id.Name(), id.Lang())
	}
	return fmt.Sprintf("the %s %s", id.Kind(), id.Name())
}

var namesSuite = hypercase.Suite[NameLists]{
	Name:        "names",
	Description: "Takes each name of each list apart with the one parser of its kind, archive.ParseMember for a section's, archive.ParseInput for an input's, archive.ParseTestID for a test's and archive.ParseHypercaseID for a hypercase's address, and records the parts, or the parser's refusal. It fails where a name the parser takes writes back as anything but itself.",
	Outputs: []decl.Output{
		{Pattern: "sections.txt", Description: "Each name of the sections list, with its input, its top-level name, its test or morphism and that test's language, and its path, where it has them, and whether it is hand-written; or why the grammar refuses it.", Inputs: decl.AllInputs},
		{Pattern: "inputs.txt", Description: "Each name of the inputs list, with the input it names and the prefix of that input's sections; or why it names none.", Inputs: decl.AllInputs},
		{Pattern: "tests.txt", Description: "Each test of the tests list, with its name and its language; or why it names no test.", Inputs: decl.AllInputs},
		{Pattern: "addresses.txt", Description: "Each address of the addresses list, with its corpus, its archive, its input, and its test and that test's language, where it has one; or why it is no address.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in NameLists) {
		for _, l := range nameLists {
			data, err := fs.ReadFile(in, "names/"+l.file)
			if err != nil {
				continue // the input has no such list
			}
			var b strings.Builder
			for i, line := range strings.Split(strings.TrimSuffix(string(data), "\n"), "\n") {
				name, err := strconv.Unquote(line)
				if err != nil {
					t.Fatalf("names/%s, line %d, is no Go string literal: %v", l.file, i+1, err)
				}
				fmt.Fprintf(&b, "%q\n", name)
				lines, back, err := l.parse(name)
				if err != nil {
					fmt.Fprintf(&b, "  refused: %v\n", err)
					continue
				}
				for _, s := range lines {
					fmt.Fprintf(&b, "  %s\n", s)
				}
				if back != name {
					t.Errorf("names/%s, line %d: %q writes back as %q", l.file, i+1, name, back)
				}
			}
			t.WriteFile(l.file+".txt", []byte(b.String()))
		}
	},
}
