package archive

import (
	"strings"
	"testing"
)

// harnessPaths are update-written members in every form the grammar has,
// with the path a harness directory keeps each at: its name less each
// language.
var harnessPaths = []struct{ name, path string }{
	{"out/evaluate/go/table.txt", "out/evaluate/table.txt"},
	{"out/evaluate/go/sub/x", "out/evaluate/sub/x"},
	{"out/evaluate/go/rust", "out/evaluate/rust"},
	{"via/parse/go/cells/A1", "via/parse/cells/A1"},
	{"variant/cycle/out/evaluate/go/error.txt", "variant/cycle/out/evaluate/error.txt"},
	{"variant/cycle/via/parse/go/cells/A1", "variant/cycle/via/parse/cells/A1"},
	{"perturbation/looped/go/in/sheet/A1", "perturbation/looped/in/sheet/A1"},
	{"perturbation/looped/go/delete", "perturbation/looped/delete"},
	{"perturbation/looped/go/declined", "perturbation/looped/declined"},
	{"perturbation/looped/go/out/evaluate/go/error.txt", "perturbation/looped/out/evaluate/error.txt"},
	{"perturbation/looped/go/via/parse/go/cells/A1", "perturbation/looped/via/parse/cells/A1"},
}

// TestHarnessPath: each update-written member's file is at its name less
// each language, and that path parses back to the member, in each
// language.
func TestHarnessPath(t *testing.T) {
	for _, tt := range harnessPaths {
		for _, lang := range []string{"go", "rust"} {
			name := tt.name
			if lang != "go" {
				name = replaceLang(name, lang)
			}
			m, err := ParseMember(name)
			if err != nil {
				t.Fatalf("ParseMember(%q): %v", name, err)
			}
			if got := m.HarnessPath(); got != tt.path {
				t.Errorf("%s keeps its file at %s, want %s", name, got, tt.path)
			}
			back, err := ParseHarnessPath(lang, tt.path)
			if err != nil {
				t.Errorf("ParseHarnessPath(%q, %q): %v", lang, tt.path, err)
				continue
			}
			if back.String() != name {
				t.Errorf("ParseHarnessPath(%q, %q) is %s, want %s", lang, tt.path, back, name)
			}
		}
	}
}

// replaceLang writes a name of Go's members as the same member of lang.
func replaceLang(name, lang string) string {
	parts := strings.Split(name, "/")
	for i, part := range parts {
		if part == "go" {
			parts[i] = lang
		}
	}
	return strings.Join(parts, "/")
}

// TestHarnessPathRefused: a path that is no update-written member's file
// is refused: one a person writes, in the archive, and one the grammar
// has no place for.
func TestHarnessPathRefused(t *testing.T) {
	for _, p := range []string{
		"in/sheet/A1",
		"flaws",
		"gaps",
		"properties",
		"variant/cycle/about",
		"variant/cycle/in/sheet/A1",
		"variant/cycle/flaws",
		"variant/cycle/delete",
		"variant/cycle/perturbation/looped/delete",
		"perturbation/looped/flaws",
		"perturbation/looped",
		"perturbation/Looped/delete",
		"out/evaluate",
		"out",
		"via/parse/A1",
		"via/parse/params/x",
		"notes.txt",
		"registry.json",
		"",
		"out/evaluate/../x",
	} {
		if m, err := ParseHarnessPath("go", p); err == nil {
			t.Errorf("ParseHarnessPath(go, %q) is %s, and should be refused", p, m)
		}
	}
}

// TestCheckRefusesWritten: an archive has only what people write, so its
// check refuses every section an update writes, in each place the grammar
// has one, and CheckWithWritten, the check of an archive merged with the
// files of harness directories, refuses none.
func TestCheckRefusesWritten(t *testing.T) {
	for _, tt := range harnessPaths {
		a := &Archive{Comment: []byte("A sheet.\n"), Sections: []Section{
			{Name: "in/sheet/A1", Data: []byte("1\n")},
			{Name: "variant/cycle/about", Data: []byte("A cycle.\n")},
			{Name: "variant/cycle/in/sheet/A1", Data: []byte("=A1\n")},
			{Name: tt.name, Data: []byte("x\n")},
		}}
		ps := a.Check()
		if len(ps) != 1 || ps[0].Section != tt.name || !strings.Contains(ps[0].Msg, "it goes in a packed file in a harness directory") {
			t.Errorf("Check of an archive with %s gives %v, want one problem of that section", tt.name, ps)
		}
		if strings.HasPrefix(tt.name, "perturbation/") || strings.Contains(tt.name, "/cycle/") {
			continue
		}
		if ps := a.CheckWithWritten(); len(ps) > 0 {
			t.Errorf("CheckWithWritten of an archive with %s gives %v, want none", tt.name, ps)
		}
	}
}
