package crosscheck

import (
	"slices"
	"testing"
)

// TestCompare: an input agrees when every test has a case and the cases
// commit the same files; it differs when a file's bytes differ or only
// some cases have the file, and the detail lists those files, sorted; it is
// unpaired when a test has no case, and the detail lists those tests in the
// cross-check's order. With a list of files to compare, a difference in any other
// file doesn't count, and a listed file that no case has is the same in all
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
		{"one test has no case", map[string]map[string][]byte{"a": f("x", "1"), "c": f("x", "1")}, nil, Unpaired, []string{"b"}},
		{"two tests have no case", map[string]map[string][]byte{"b": f("x", "1")}, nil, Unpaired, []string{"a", "c"}},
		{"a difference outside the listed files", map[string]map[string][]byte{"a": f("x", "1", "y", "2"), "b": f("x", "1", "y", "3"), "c": f("x", "1")}, []string{"x"}, Agrees, nil},
		{"a difference in a listed file", map[string]map[string][]byte{"a": f("x", "1", "y", "2"), "b": f("x", "1", "y", "3"), "c": f("x", "1", "y", "2")}, []string{"y", "x"}, Differs, []string{"y"}},
		{"a listed file that no case has", map[string]map[string][]byte{"a": f("x", "1"), "b": f("x", "1"), "c": f("x", "1")}, []string{"w", "x"}, Agrees, nil},
	} {
		standing, detail := Compare(tests, tt.files, tt.only)
		if standing != tt.standing || !slices.Equal(detail, tt.detail) {
			t.Errorf("%s: %s %q, want %s %q", tt.name, standing, detail, tt.standing, tt.detail)
		}
	}
}
