package archive

import (
	"bytes"
	"errors"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/hooks"
)

// TestValidName: ValidName accepts what the naming rule's regular
// expression matches, and nothing else, over every string of up to five
// bytes drawn from letters, digits, a hyphen, and bytes the rule refuses:
// an uppercase letter, an underscore, a dot, and the first byte of a
// letter outside ASCII.
func TestValidName(t *testing.T) {
	rule := regexp.MustCompile(`^[a-z][a-z0-9]*(-[a-z0-9]+)*$`)
	const alphabet = "az09-A_.\xc3"
	var each func(s string)
	each = func(s string) {
		if got, want := ValidName(s), rule.MatchString(s); got != want {
			t.Errorf("ValidName(%q) = %v, want %v", s, got, want)
		}
		if len(s) == 5 {
			return
		}
		for i := range len(alphabet) {
			each(s + alphabet[i:i+1])
		}
	}
	each("")
}

// TestTestIDValid: a TestID is valid exactly when ParseTestID accepts its
// String, over each pair of a name and a language drawn from names the
// naming rule accepts, names it refuses, and the two words a test's name
// can't be.
func TestTestIDValid(t *testing.T) {
	words := []string{"evaluate", "evaluate-iterative", "go", "rust", "Go", "my test", "", "a/b", Variant, Perturbation}
	for _, name := range words {
		for _, l := range words {
			id := NewTestID(name, l)
			parsed, err := ParseTestID(id.String())
			if got, want := id.Valid(), err == nil && parsed == id; got != want {
				t.Errorf("NewTestID(%q, %q).Valid() = %v, and ParseTestID(%q) gives %v, %v", name, l, got, id.String(), parsed, err)
			}
		}
	}
}

// TestParsePerturbationID: ParsePerturbationID accepts exactly the
// <name>/<lang> whose name and language the naming rule accepts, and gives
// back the variant NameAndLang writes it from, over each pair of a name and
// a language drawn from names the rule accepts and names it refuses; and it
// refuses text with no language, or more after it.
func TestParsePerturbationID(t *testing.T) {
	words := []string{"looped", "upper-case", "go", "rust", "Go", "my name", "", Variant, Perturbation}
	for _, name := range words {
		for _, l := range words {
			id := PerturbationID(name, l)
			s := id.NameAndLang()
			parsed, err := ParsePerturbationID(s)
			if valid := ValidName(name) && ValidName(l); valid != (err == nil) {
				t.Errorf("ParsePerturbationID(%q) gives %v, %v, and the naming rule accepts both parts: %v", s, parsed, err, valid)
			} else if err == nil && (parsed != id || parsed.NameAndLang() != s) {
				t.Errorf("ParsePerturbationID(%q) = %v, which writes %q, want %v", s, parsed, parsed.NameAndLang(), id)
			}
		}
	}
	for _, s := range []string{"looped", "looped/go/x", "looped/", "/go", "perturbation/looped/go"} {
		if id, err := ParsePerturbationID(s); err == nil {
			t.Errorf("ParsePerturbationID(%q) = %v, and should fail", s, id)
		}
	}
	for _, id := range []InputID{{}, VariantID("doubled")} {
		if s := id.NameAndLang(); s != "" {
			t.Errorf("%v.NameAndLang() = %q, want \"\": only a perturbation's variant has one", id, s)
		}
	}
}

const wellFormed = `Pancakes for two.
-- in/recipe/pancakes.txt --
serves: 2
flour: 100 g
-- out/scale/go/card.txt --
serves: 4
flour: 200 g
-- out/scale/go/empty --
`

func TestRoundTrip(t *testing.T) {
	a := Parse([]byte(wellFormed))
	if got := string(a.Format()); got != wellFormed {
		t.Errorf("formatting a parsed archive changed it:\n%s", got)
	}
	if ps := a.CheckWithWritten(); len(ps) > 0 {
		t.Errorf("a well-formed archive has problems: %v", ps)
	}
	if !placed([]byte(wellFormed)) {
		t.Error("a well-formed archive isn't placed")
	}
}

// TestParseDoesNotAlias: an append to the comment, or to a section, leaves
// every other section as it was.
func TestParseDoesNotAlias(t *testing.T) {
	a := Parse([]byte(wellFormed))
	a.Comment = append(a.Comment, "A longer comment, long enough to run over the next section.\n"...)
	if got, want := string(a.Sections[0].Data), "serves: 2\nflour: 100 g\n"; got != want {
		t.Errorf("an append to the comment changed the first section to %q", got)
	}
	a.Sections[0].Data = append(a.Sections[0].Data, "A longer line, long enough to run over the next section.\n"...)
	if got, want := string(a.Sections[1].Data), "serves: 4\nflour: 200 g\n"; got != want {
		t.Errorf("an append to the first section changed the second to %q", got)
	}
}

func TestHolds(t *testing.T) {
	for _, tt := range []struct {
		data string
		want string // "" when it holds
	}{
		{"", ""},
		{"a\n", ""},
		{"a\n\n", ""},
		{"a\r\n", ""},
		{"a", "it has no final newline"},
		{"a\n-- b --\n", "its line 2 is shaped like a section marker"},
		{"-- b --\n", "its line 1 is shaped like a section marker"},
		{"a\n-- b --\r\n", "its line 2 is shaped like a section marker"},
		{"a\n--  --\n", ""},   // an empty name is no marker
		{"a\n-- b -\n", ""},   // nor is a line without the closing --
		{"a\n -- b --\n", ""}, // nor one that doesn't start the line
	} {
		err := Holds([]byte(tt.data))
		switch {
		case tt.want == "" && err != nil:
			t.Errorf("Holds(%q) = %v, want nil", tt.data, err)
		case tt.want != "" && (err == nil || !strings.Contains(err.Error(), tt.want)):
			t.Errorf("Holds(%q) = %v, want %q", tt.data, err, tt.want)
		}
	}
}

func TestHoldsName(t *testing.T) {
	for _, tt := range []struct {
		name string
		want string // "" when it holds
	}{
		{"via/import/go/sheet/A1", ""},
		{"via/import/go/sheet/A 1", ""},
		{"via/import/go/sheet/A1 ", `its name reads back as "via/import/go/sheet/A1", since an archive trims the spaces around a section's name`},
		{" via/import/go/sheet/A1", `its name reads back as "via/import/go/sheet/A1"`},
		{"via/import/go/sheet/A1\t", `its name reads back as "via/import/go/sheet/A1"`},
		{"via/import/go/sheet/A1\nB1", "its name holds a newline, which ends a section's marker line"},
		{"via/import/go/sheet/A1\n", "its name holds a newline"},
	} {
		err := HoldsName(tt.name)
		switch {
		case tt.want == "" && err != nil:
			t.Errorf("HoldsName(%q) = %v, want nil", tt.name, err)
		case tt.want != "" && (err == nil || !strings.Contains(err.Error(), tt.want)):
			t.Errorf("HoldsName(%q) = %v, want %q", tt.name, err, tt.want)
		}
	}
}

// TestUnpackable: a section name with a newline, or that isn't UTF-8, is
// one no packed file can have the member of, reported quoted, and a name
// of other odd characters is one it can have. CheckVia reports it for a
// product's file.
func TestUnpackable(t *testing.T) {
	const msg = "a packed file can't have a member of that name: "
	got := Unpackable([]string{"out/x/go/a", "out/x/go/a\nb", "out/x/go/\xff", "out/x/go/ a:b?", "out/x/go/.hypercase-tmp-1"})
	want := []Problem{
		{Section: `"out/x/go/a\nb"`, Msg: msg + "it has a newline, which would end the member's header"},
		{Section: `"out/x/go/\xff"`, Msg: msg + "it isn't UTF-8"},
	}
	if !slices.Equal(got, want) {
		t.Errorf("Unpackable = %v, want %v", got, want)
	}
	got = CheckVia(InputID{}, NewTestID("import", "go"), []string{"quote/a", "quote/a\nb"})
	want = []Problem{{Section: `"via/import/go/quote/a\nb"`, Msg: msg + "it has a newline, which would end the member's header"}}
	if !slices.Equal(got, want) {
		t.Errorf("CheckVia = %v, want %v", got, want)
	}
}

func TestWriteRefusesWhatReadsBackDifferently(t *testing.T) {
	dir := t.TempDir()
	name := filepath.Join(dir, "x.txtar")
	if err := os.WriteFile(name, []byte(wellFormed), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, data := range []string{"no newline", "a\n-- b --\n"} {
		a := Parse([]byte(wellFormed))
		a.Sections = append(a.Sections, Section{Name: "out/scale/go/x", Data: []byte(data)})
		if err := Write(name, a); err == nil {
			t.Errorf("Write of %q succeeded", data)
		}
		if got, _ := os.ReadFile(name); string(got) != wellFormed {
			t.Errorf("a refused write changed the file:\n%s", got)
		}
	}
	entries, _ := os.ReadDir(dir)
	if len(entries) != 1 {
		t.Errorf("a refused write left files: %v", entries)
	}
}

func TestFailedWriteLeavesTheFile(t *testing.T) {
	dir := t.TempDir()
	name := filepath.Join(dir, "x.txtar")
	if err := os.WriteFile(name, []byte(wellFormed), 0o644); err != nil {
		t.Fatal(err)
	}
	a := Parse([]byte(wellFormed))
	a.Sections[1].Data = []byte("serves: 8\n")
	var sawTemp string
	hooks.AfterTemp = func(tmp string) error {
		sawTemp = tmp
		if !IsTemp(tmp) || strings.HasSuffix(tmp, ".txtar") {
			t.Errorf("the temp file %s isn't named as a temp file", tmp)
		}
		return errors.New("disk full")
	}
	err := Write(name, a)
	hooks.AfterTemp = nil
	if err == nil || sawTemp == "" {
		t.Fatalf("Write = %v, and the hook saw %q", err, sawTemp)
	}
	if got, _ := os.ReadFile(name); string(got) != wellFormed {
		t.Errorf("a failed write changed the file:\n%s", got)
	}
	if entries, _ := os.ReadDir(dir); len(entries) != 1 {
		t.Errorf("a failed write left its temp file: %v", entries)
	}
	if err := Write(name, a); err != nil {
		t.Fatalf("the next write failed: %v", err)
	}
	if got, _ := os.ReadFile(name); !bytes.Contains(got, []byte("serves: 8\n")) {
		t.Errorf("the next write didn't land:\n%s", got)
	}
}

// TestWriteFileKeepsMode: a write replaces a file's bytes and keeps its
// mode, and a new file is 0644.
func TestWriteFileKeepsMode(t *testing.T) {
	dir := t.TempDir()
	for _, mode := range []fs.FileMode{0o600, 0o664, 0o755} {
		name := filepath.Join(dir, mode.String()+".txtar")
		if err := os.WriteFile(name, []byte(wellFormed), 0o600); err != nil {
			t.Fatal(err)
		}
		if err := os.Chmod(name, mode); err != nil {
			t.Fatal(err)
		}
		if err := WriteFile(name, []byte("An input.\n")); err != nil {
			t.Fatal(err)
		}
		if fi, err := os.Stat(name); err != nil {
			t.Fatal(err)
		} else if fi.Mode() != mode {
			t.Errorf("a write over a file of mode %v left it %v", mode, fi.Mode())
		}
	}
	name := filepath.Join(dir, "new.txtar")
	if err := WriteFile(name, []byte("An input.\n")); err != nil {
		t.Fatal(err)
	}
	if fi, err := os.Stat(name); err != nil {
		t.Fatal(err)
	} else if fi.Mode() != 0o644 {
		t.Errorf("a new file's mode is %v, not %v", fi.Mode(), fs.FileMode(0o644))
	}
}

func TestView(t *testing.T) {
	a := Parse([]byte(`A sheet.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- in/recipe/pancakes.txt --
serves: 2
-- in/deep/a/b/c --
c
-- out/evaluate/go/values.txt --
A1 6
`))
	v := a.View()
	if err := fstest.TestFS(v, "sheet/A1", "sheet/B1", "recipe/pancakes.txt", "deep/a/b/c"); err != nil {
		t.Fatal(err)
	}
	paths, err := Paths(v)
	if err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(paths, " "); got != "deep/a/b/c recipe/pancakes.txt sheet/A1 sheet/B1" {
		t.Errorf("Paths = %s", got)
	}
	if _, err := fs.Stat(v, "out"); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("the view holds out/: %v", err)
	}
	// A reader that changes what it read changes nothing for the next.
	data, _ := fs.ReadFile(v, "sheet/B1")
	data[0] = '9'
	if again, _ := fs.ReadFile(v, "sheet/B1"); string(again) != "3\n" {
		t.Errorf("the view changed under its reader: %q", again)
	}
}

func TestEmptyView(t *testing.T) {
	if err := fstest.TestFS(Parse([]byte("Nothing.\n")).View()); err != nil {
		t.Fatal(err)
	}
}

func TestPlace(t *testing.T) {
	a := Parse([]byte(`Out of place.
-- out/b/go/x --
b
-- in/t/1 --
1
-- out/a/go/y --
a
-- in/t/2 --
2
`))
	want := `Out of place.
-- in/t/1 --
1
-- in/t/2 --
2
-- out/a/go/y --
a
-- out/b/go/x --
b
`
	if got := string(a.Place().Format()); got != want {
		t.Errorf("Place:\n%s", got)
	}
	if placed(a.Format()) {
		t.Error("an archive out of place reads as placed")
	}
}

// TestPlaceVia: an input's via/ sections sit between its inputs and its
// outputs, sorted by name: in the base and in a hand-written variant after
// the hand-written sections, and in a perturbation's variant after its in/,
// delete and declined.
func TestPlaceVia(t *testing.T) {
	a := Parse([]byte(`Products out of place.
-- via/import/go/sheet/B1 --
b
-- in/csv/x.csv --
1
-- out/import/go/outcome --
accepted
-- via/import/go/sheet/A1 --
a
-- variant/v/about --
A variant.
-- variant/v/out/import/go/outcome --
accepted
-- variant/v/via/import/go/sheet/A1 --
va
-- variant/v/in/csv/x.csv --
2
-- perturbation/t/go/via/import/go/sheet/A1 --
ta
-- perturbation/t/go/out/import/go/outcome --
accepted
-- perturbation/t/go/declined --
it doesn't apply
-- perturbation/t/go/delete --
csv/y.csv
-- perturbation/t/go/in/csv/x.csv --
3
`))
	want := `Products out of place.
-- in/csv/x.csv --
1
-- via/import/go/sheet/A1 --
a
-- via/import/go/sheet/B1 --
b
-- out/import/go/outcome --
accepted
-- variant/v/about --
A variant.
-- variant/v/in/csv/x.csv --
2
-- variant/v/via/import/go/sheet/A1 --
va
-- variant/v/out/import/go/outcome --
accepted
-- perturbation/t/go/in/csv/x.csv --
3
-- perturbation/t/go/delete --
csv/y.csv
-- perturbation/t/go/declined --
it doesn't apply
-- perturbation/t/go/via/import/go/sheet/A1 --
ta
-- perturbation/t/go/out/import/go/outcome --
accepted
`
	if got := string(a.Place().Format()); got != want {
		t.Errorf("Place:\n%s", got)
	}
	if placed(a.Format()) {
		t.Error("an archive out of place reads as placed")
	}
	if !placed([]byte(want)) {
		t.Error("the placed archive doesn't read as placed")
	}
}

func TestNoTesting(t *testing.T) {
	for _, pkg := range []string{"github.com/sdboyer/hypercase/archive", "github.com/sdboyer/hypercase/decl"} {
		out, err := exec.Command("go", "list", "-deps", pkg).Output()
		if err != nil {
			t.Fatal(err)
		}
		for _, dep := range strings.Fields(string(out)) {
			if dep == "testing" {
				t.Errorf("%s imports testing", pkg)
			}
		}
	}
}

// TestParseProperties: a properties section states P with a property's
// name, and anti-P with anti, one space and the name, each property once.
func TestParseProperties(t *testing.T) {
	for _, tt := range []struct {
		data string
		want []Statement
		errs []string
	}{
		{"circular\n", []Statement{{Property: "circular"}}, nil},
		{"anti circular\nfirst-row-empty\n", []Statement{{Property: "circular", Anti: true}, {Property: "first-row-empty"}}, nil},
		// anti alone is a property's name, and anti anti states anti-P of it.
		{"anti\n", []Statement{{Property: "anti"}}, nil},
		{"anti anti\n", []Statement{{Property: "anti", Anti: true}}, nil},
		{"", nil, []string{"properties: the section is empty; an input that states no property has no properties section"}},
		{"circular\n\n", []Statement{{Property: "circular"}}, []string{"properties, line 2: the line is blank"}},
		{"anti  circular\n", nil, []string{`properties, line 1: "anti  circular" is neither`}},
		{"Circular\n", nil, []string{`properties, line 1: "Circular" is neither a property's name, which states P, nor anti, one space and a property's name, which states anti-P; a name is lowercase`}},
		{"circular\nanti circular\n", []Statement{{Property: "circular"}}, []string{"properties, line 2: circular is stated on lines 1 and 2, where a section states a property once"}},
	} {
		got, ps := ParseProperties([]byte(tt.data))
		if !slices.Equal(got, tt.want) {
			t.Errorf("ParseProperties(%q) = %v, want %v", tt.data, got, tt.want)
		}
		if len(ps) != len(tt.errs) {
			t.Errorf("ParseProperties(%q) has problems %v, want %d", tt.data, ps, len(tt.errs))
			continue
		}
		for i, w := range tt.errs {
			if !strings.HasPrefix(ps[i].String(), w) {
				t.Errorf("ParseProperties(%q) problem %d is %q, want it to start %q", tt.data, i, ps[i], w)
			}
		}
	}
	for _, st := range []Statement{{Property: "circular"}, {Property: "circular", Anti: true}} {
		if got, _ := ParseProperties([]byte(st.String() + "\n")); !slices.Equal(got, []Statement{st}) {
			t.Errorf("%v doesn't read back from its line %q: %v", st, st.String(), got)
		}
	}
}

// TestParseDifferences: a differences section says, a line each, that two
// languages' cases of one test differ by design: the two tests, the
// document that says why, then why, each space one space, and each pair of
// cases once, in either order.
func TestParseDifferences(t *testing.T) {
	goEcho, rustEcho := NewTestID("echo", "go"), NewTestID("echo", "rust")
	line := func(n int, raw, doc, text string, x, y TestID) Difference {
		return Difference{Tests: [2]TestID{x, y}, Doc: doc, Text: text, Line: n, Raw: raw}
	}
	const byDesign = "echo/go echo/rust docs/echo.md Rust's echo spells its values out."
	for _, tt := range []struct {
		data string
		want []Difference
		errs []string
	}{
		{byDesign + "\n", []Difference{line(1, byDesign, "docs/echo.md", "Rust's echo spells its values out.", goEcho, rustEcho)}, nil},
		{"echo/rust echo/go https://example.com/echo#spelling Rust's echo spells its values out.\n", []Difference{line(1, "echo/rust echo/go https://example.com/echo#spelling Rust's echo spells its values out.", "https://example.com/echo#spelling", "Rust's echo spells its values out.", rustEcho, goEcho)}, nil},
		{"", nil, []string{"differences: the section is empty; an input whose languages' cases differ by design in no test has no differences section"}},
		{byDesign + "\n\n", []Difference{line(1, byDesign, "docs/echo.md", "Rust's echo spells its values out.", goEcho, rustEcho)}, []string{"differences, line 2: the line is blank"}},
		{"echo/go\n", nil, []string{"differences, line 1: the line names one case, and a line names two cases: <name>/<lang> <name>/<lang>, one test's name in two languages, then the document that says why their cases differ, then why"}},
		{"echo/go \n", nil, []string{"differences, line 1: the line names one case"}},
		{" echo/go echo/rust docs/echo.md Why.\n", nil, []string{"differences, line 1: the line starts with a space, or has two in a row before its text: one space separates each two of its words"}},
		{"echo/go  echo/rust docs/echo.md Why.\n", nil, []string{"differences, line 1: the line starts with a space, or has two in a row before its text"}},
		{"echo echo/rust docs/echo.md Why.\n", nil, []string{`differences, line 1: the line's word 1 is "echo", which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go`}},
		{"echo/go shout/rust docs/echo.md Why.\n", nil, []string{"differences, line 1: the line names echo/go and shout/rust, cases of two tests: a line says that one test's cases differ in two languages, so both are of one name"}},
		{"echo/go echo/go docs/echo.md Why.\n", nil, []string{"differences, line 1: the line names echo/go twice: a line says that one test's cases differ in two languages"}},
		{"echo/go echo/rust\n", nil, []string{"differences, line 1: the line names echo/go and echo/rust and cites no document: after the two cases, cite the document that says why they differ, a URL or a slash path from the top of the repository, then say why"}},
		{"echo/go echo/rust  Why.\n", nil, []string{"differences, line 1: the line starts with a space, or has two in a row before its text"}},
		{"echo/go echo/rust \n", nil, []string{"differences, line 1: the line names echo/go and echo/rust and cites no document"}},
		{"echo/go echo/rust ../echo.md Why.\n", nil, []string{`differences, line 1: the line cites "../echo.md", which is neither a URL nor a slash path from the top of the repository`}},
		{"echo/go echo/rust docs/echo.md\n", nil, []string{"differences, line 1: the line cites docs/echo.md and says nothing of why echo/go and echo/rust differ: say why after the document"}},
		{"echo/go echo/rust docs/echo.md  Why.\n", nil, []string{"differences, line 1: the line starts with a space, or has two in a row before its text"}},
		{"echo/go echo/rust docs/echo.md Why.  Twice spaced.\n", []Difference{line(1, "echo/go echo/rust docs/echo.md Why.  Twice spaced.", "docs/echo.md", "Why.  Twice spaced.", goEcho, rustEcho)}, nil},
		// Nothing checks that a document exists, nor that the word after
		// the two cases is meant as one: a line that cites none, whose
		// text's first word is a slash path, parses with that word as its
		// document; and any word holding :// is a URL. Today's behavior,
		// which sdboyer/hypercase#306 tracks.
		{"echo/go echo/rust Rust's echo spells its values out.\n", []Difference{line(1, "echo/go echo/rust Rust's echo spells its values out.", "Rust's", "echo spells its values out.", goEcho, rustEcho)}, nil},
		{"echo/go echo/rust ../a://b Why.\n", []Difference{line(1, "echo/go echo/rust ../a://b Why.", "../a://b", "Why.", goEcho, rustEcho)}, nil},
		{byDesign + "\necho/rust echo/go docs/echo.md Why again.\n", []Difference{line(1, byDesign, "docs/echo.md", "Rust's echo spells its values out.", goEcho, rustEcho)}, []string{"differences, line 2: lines 1 and 2 both say echo/rust and echo/go differ"}},
	} {
		got, ps := ParseDifferences([]byte(tt.data))
		if !slices.Equal(got, tt.want) {
			t.Errorf("ParseDifferences(%q) = %v, want %v", tt.data, got, tt.want)
		}
		if len(ps) != len(tt.errs) {
			t.Errorf("ParseDifferences(%q) has problems %v, want %d", tt.data, ps, len(tt.errs))
			continue
		}
		for i, w := range tt.errs {
			if !strings.HasPrefix(ps[i].String(), w) {
				t.Errorf("ParseDifferences(%q) problem %d is %q, want it to start %q", tt.data, i, ps[i], w)
			}
		}
	}
	if got, _ := ParseDifferencesIn("variant/doubled/differences", []byte("echo/go\n")); got != nil {
		t.Errorf("a refused line parsed as %v", got)
	}
	if _, ps := ParseDifferencesIn("variant/doubled/differences", []byte("echo/go\n")); len(ps) != 1 || !strings.HasPrefix(ps[0].String(), "variant/doubled/differences, line 1: ") {
		t.Errorf("a hand-written variant's problem is %v, want one that names its section", ps)
	}
}

// TestIsTempOf: the temp file WriteFile makes for a file is that file's,
// and no other file's in the directory: not that of a file whose name
// starts with the first's, nor one whose name is the first's and more.
func TestIsTempOf(t *testing.T) {
	dir := t.TempDir()
	var temp string
	hooks.AfterTemp = func(tmp string) error {
		temp = tmp
		return errors.New("stop")
	}
	err := WriteFile(filepath.Join(dir, "a.json"), []byte("{}\n"))
	hooks.AfterTemp = nil
	if err == nil || temp == "" {
		t.Fatalf("WriteFile = %v, and the hook saw %q", err, temp)
	}
	for _, tt := range []struct {
		name, file string
		want       bool
	}{
		{temp, "a.json", true},
		{filepath.Base(temp), "a.json", true},
		{temp, "b.json", false},
		{temp, "a.jso", false},
		{".hypercase-tmp-a.json-b.json-123", "a.json", false},
		{".hypercase-tmp-a.json-b.json-123", "a.json-b.json", true},
		{".hypercase-tmp-a.json-", "a.json", false},
		{"a.json", "a.json", false},
	} {
		if got := IsTempOf(tt.name, tt.file); got != tt.want {
			t.Errorf("IsTempOf(%q, %q) = %t, want %t", tt.name, tt.file, got, tt.want)
		}
	}
}

// placed reports whether the archive's bytes are its sections in their
// places, as Place places them, in txtar's canonical form.
func placed(data []byte) bool {
	return bytes.Equal(Parse(data).Place().Format(), data)
}
