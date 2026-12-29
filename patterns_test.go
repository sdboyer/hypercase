package hypercase

import (
	"path"
	"testing"
)

// TestMatchesOnly: matchesOnly reports a pattern of one path segment that
// matches a name and nothing else, as path.Match has it: a pattern of the
// name's characters, each as itself, escaped, or in a class that admits it
// alone. A pattern of a wildcard, a negated class, or a class of more than
// one character matches other names too, and so does one of other
// characters. Each answer agrees with path.Match over the name and the
// names one edit away from it.
func TestMatchesOnly(t *testing.T) {
	t.Parallel()
	const name = "via"
	// near holds names one edit away from name, over the letters of its
	// classes below and others.
	near := []string{"", "Via", "via/x"}
	const letters = "abhijkuvwx"
	for i := 0; i <= len(name); i++ {
		if i < len(name) {
			near = append(near, name[:i]+name[i+1:])
		}
		for _, c := range letters {
			near = append(near, name[:i]+string(c)+name[i:])
			if i < len(name) && byte(c) != name[i] {
				near = append(near, name[:i]+string(c)+name[i+1:])
			}
		}
	}
	for _, c := range []struct {
		pattern string
		want    bool
	}{
		{"via", true},
		{`\via`, true},
		{`v\i\a`, true},
		{"[v]ia", true},
		{"v[i]a", true},
		{"[v][i][a]", true},
		{"[vv]ia", true},
		{"[v-v]ia", true},
		{`[\v]ia`, true},
		{`[\v-v]i[a-\a]`, true},
		{"*", false},
		{"*/parse", false},
		{"via*", false},
		{"*via", false},
		{"v?a", false},
		{"[^x]ia", false},
		{"[u-v]ia", false},
		{"[v-w]ia", false},
		{"[uv]ia", false},
		{"vi", false},
		{"vias", false},
		{"xvia", false},
		{"Via", false},
		{"[V]ia", false},
		{"ia", false},
		{"", false},
	} {
		if got := matchesOnly(c.pattern, name); got != c.want {
			t.Errorf("matchesOnly(%q, %q) = %v, want %v", c.pattern, name, got, c.want)
		}
		ok, err := path.Match(c.pattern, name)
		if err != nil {
			t.Fatalf("path.Match(%q, %q): %v", c.pattern, name, err)
		}
		var others []string
		for _, n := range near {
			if m, _ := path.Match(c.pattern, n); m {
				others = append(others, n)
			}
		}
		if only := ok && len(others) == 0; only != c.want {
			t.Errorf("%q matches %s alone: %v, as path.Match has it over %q and the names one edit away (it matches %q), and the case says %v", c.pattern, name, only, name, others, c.want)
		}
	}
}
