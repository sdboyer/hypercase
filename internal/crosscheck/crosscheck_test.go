package crosscheck

import (
	"slices"
	"testing"
)

// TestCompare: an input agrees when every test has a hypercase and the hypercases
// commit the same files; it differs when a file's bytes differ or only
// some hypercases have the file, and the detail lists those files, sorted; it is
// unpaired when a test has no hypercase, and the detail lists those tests in the
// cross-check's order. With a list of files to compare, a difference in any other
// file doesn't count, and a listed file that no hypercase has is the same in all
// of them.
func TestCompare(t *testing.T) {
	f := func(pairs ...string) map[string][]byte {
		m := map[string][]byte{}
		for i := 0; i < len(pairs); i += 2 {
			m[pairs[i]] = []byte(pairs[i+1])
		}
		return m
	}
	tests := []string{"a", "b", "c"}
	for _, tt := range []struct {
		name     string
		files    map[string]map[string][]byte
		only     []string
		standing string
		detail   []string
	}{
		{"the same files", map[string]map[string][]byte{"a": f("x", "1", "y", "2"), "b": f("x", "1", "y", "2"), "c": f("x", "1", "y", "2")}, nil, Agrees, nil},
		{"no files at all", map[string]map[string][]byte{"a": f(), "b": f(), "c": f()}, nil, Agrees, nil},
		{"one file's bytes differ in the last test", map[string]map[string][]byte{"a": f("x", "1", "y", "2"), "b": f("x", "1", "y", "2"), "c": f("x", "1", "y", "3")}, nil, Differs, []string{"y"}},
		{"two files differ", map[string]map[string][]byte{"a": f("x", "1", "y", "2"), "b": f("x", "0", "y", "0"), "c": f("x", "1", "y", "2")}, nil, Differs, []string{"x", "y"}},
		{"only the first test has a file", map[string]map[string][]byte{"a": f("x", "1", "z", ""), "b": f("x", "1"), "c": f("x", "1")}, nil, Differs, []string{"z"}},
		{"only a later test has a file", map[string]map[string][]byte{"a": f("x", "1"), "b": f("x", "1", "z", ""), "c": f("x", "1")}, nil, Differs, []string{"z"}},
		{"one test has no hypercase", map[string]map[string][]byte{"a": f("x", "1"), "c": f("x", "1")}, nil, Unpaired, []string{"b"}},
		{"two tests have no hypercase", map[string]map[string][]byte{"b": f("x", "1")}, nil, Unpaired, []string{"a", "c"}},
		{"a difference outside the listed files", map[string]map[string][]byte{"a": f("x", "1", "y", "2"), "b": f("x", "1", "y", "3"), "c": f("x", "1")}, []string{"x"}, Agrees, nil},
		{"a difference in a listed file", map[string]map[string][]byte{"a": f("x", "1", "y", "2"), "b": f("x", "1", "y", "3"), "c": f("x", "1", "y", "2")}, []string{"y", "x"}, Differs, []string{"y"}},
		{"a listed file that no hypercase has", map[string]map[string][]byte{"a": f("x", "1"), "b": f("x", "1"), "c": f("x", "1")}, []string{"w", "x"}, Agrees, nil},
	} {
		standing, detail := Compare(tests, tt.files, tt.only)
		if standing != tt.standing || !slices.Equal(detail, tt.detail) {
			t.Errorf("%s: %s %q, want %s %q", tt.name, standing, detail, tt.standing, tt.detail)
		}
	}
}

// TestIsPattern: a pattern is a test's name with * for one of its words,
// first, last, in between, or alone; * inside a word, two of them, or
// words that break the naming rule make no pattern, and nor does a name.
func TestIsPattern(t *testing.T) {
	for s, want := range map[string]bool{
		"*": true, "*-iterative": true, "rs-*": true, "go-*-test": true,
		"evaluate": false, "": false, "ev*": false, "*ate": false, "*-*": false, "**": false,
		"-*": false, "*-": false, "Rs-*": false, "rs--*": false, "*-2x": true, "2x-*": false,
	} {
		if got := IsPattern(s); got != want {
			t.Errorf("IsPattern(%q) = %v, want %v", s, got, want)
		}
	}
}

// TestPairs: names make one group, as given. With patterns, each test the
// first matches makes a group, with the names the others make of the same
// words, whether or not a test has that name; the * stands for whole
// words, one or more, so *-iterative matches no test named iterative and
// nothing in which iterative is part of a word; the groups follow the order
// of the tests; and a first pattern that matches no test makes no group.
func TestPairs(t *testing.T) {
	tests := []string{"a-iterative", "b-c-iterative", "evaluate", "evaluate-iterative", "iterative", "lone-iterative", "noniterative"}
	for _, tt := range []struct {
		name  string
		given []string
		want  [][]string
	}{
		{"names", []string{"evaluate", "evaluate-iterative"}, [][]string{{"evaluate", "evaluate-iterative"}}},
		{"names, in the order given", []string{"evaluate-iterative", "evaluate"}, [][]string{{"evaluate-iterative", "evaluate"}}},
		{"a suffix pattern", []string{"*-iterative", "*"}, [][]string{{"a-iterative", "a"}, {"b-c-iterative", "b-c"}, {"evaluate-iterative", "evaluate"}, {"lone-iterative", "lone"}}},
		{"three patterns", []string{"*-iterative", "*", "go-*"}, [][]string{{"a-iterative", "a", "go-a"}, {"b-c-iterative", "b-c", "go-b-c"}, {"evaluate-iterative", "evaluate", "go-evaluate"}, {"lone-iterative", "lone", "go-lone"}}},
		{"a prefix pattern", []string{"rs-*", "*"}, nil},
	} {
		if got := Pairs(tt.given, tests); !slices.EqualFunc(got, tt.want, slices.Equal) {
			t.Errorf("%s: Pairs(%q) = %q, want %q", tt.name, tt.given, got, tt.want)
		}
	}
	// a-* and *-a name a-a twice, so a-a has no group: it would be
	// compared with itself.
	swapped := []string{"a-a", "a-b", "b-a"}
	if got, want := Pairs([]string{"a-*", "*-a"}, swapped), [][]string{{"a-b", "b-a"}}; !slices.EqualFunc(got, want, slices.Equal) {
		t.Errorf("Pairs(%q, %q) = %q, want %q", []string{"a-*", "*-a"}, swapped, got, want)
	}
}
