package conflict

import (
	"os"
	"strings"
	"testing"
)

// TestFind: Find finds the first line of git's conflict markers, in the
// style a merge writes by default and in diff3's, and nothing in a file
// without all three lines, in order.
func TestFind(t *testing.T) {
	for _, c := range []struct {
		name, data string
		off        int // -1 where there are no markers
	}{
		{"merge", "== a 2 ==\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> main\n\n", 10},
		{"diff3", "{\n<<<<<<< ours\n  \"a\": 1\n||||||| base\n  \"a\": 0\n=======\n  \"a\": 2\n>>>>>>> theirs\n}\n", 2},
		{"at the end", "<<<<<<< HEAD\n=======\n>>>>>>> main", 0},
		{"none", "== out/echo/outcome 7 ==\npassed\n\n", -1},
		{"middle alone", "a\n=======\nb\n", -1},
		{"out of order", ">>>>>>> main\n=======\n<<<<<<< HEAD\n", -1},
		{"no space after the marker", "<<<<<<<HEAD\n=======\n>>>>>>>main\n", -1},
		{"middle with more", "<<<<<<< HEAD\n======= x\n>>>>>>> main\n", -1},
	} {
		off, ok := Find([]byte(c.data))
		if ok != (c.off >= 0) || ok && off != c.off {
			t.Errorf("%s: Find gives %d, %v, want %d", c.name, off, ok, c.off)
		}
	}
}

// TestError: the message names the file and the byte, and gives the
// procedure, which says what AGENTS.md's rule 8 says of a merge conflict
// in hypercase's own repository.
func TestError(t *testing.T) {
	got := (&Error{Path: "testdata/hypercase/go/_top/sheet/twice.hypercase", Offset: 10}).Error()
	want := "testdata/hypercase/go/_top/sheet/twice.hypercase has git's conflict markers at byte 10. " + Procedure
	if got != want {
		t.Errorf("got %q, want %q", got, want)
	}
	agents, err := os.ReadFile("../../AGENTS.md")
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range []struct{ procedure, rule string }{
		{"An update writes every file under testdata/hypercase/", "An update writes everything under `testdata/hypercase/`"},
		{"take the main branch's side of every file under testdata/hypercase/", "take main's side of every file under `testdata/hypercase/`"},
		{"run each language's update until it changes nothing, then run the tests normally", "run each language's update until it changes nothing, run the tests normally"},
	} {
		if !strings.Contains(Procedure, c.procedure) {
			t.Errorf("the procedure lacks %q: %s", c.procedure, Procedure)
		}
		if !strings.Contains(strings.Join(strings.Fields(string(agents)), " "), c.rule) {
			t.Errorf("AGENTS.md's rule 8 lacks %q, which the procedure says as %q: change the two together", c.rule, c.procedure)
		}
	}
}
