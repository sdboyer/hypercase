package hypercase

import (
	"strings"
	"testing"
)

// The functions TestPanicSite panics in, each named for where its panic
// comes from.

type evaluator struct{ cells map[string]*string }

type resolver struct{ names map[string]*string }

// eval and resolve each dereference a nil pointer: the two panics have
// one value, and come from two functions.
func (e *evaluator) eval(cell string) string   { return *e.cells[cell] }
func (r *resolver) resolve(name string) string { return *r.names[name] }

// explicit panics with a value of its own.
func explicit() { panic("a cycle through A1") }

// indexed indexes past its slice's end, a panic the runtime raises.
func indexed(i int) int { return []int{1, 2}[i] }

// assigned assigns to a nil map, a panic the runtime raises.
func assigned() {
	var m map[string]int
	m["A1"] = 1
}

// repeated passes strings.Repeat a negative count, a panic strings
// raises.
func repeated() string { return strings.Repeat("A1", -1) }

// repanicked recovers the panic of explicit, then panics again, with the
// value it recovered.
func repanicked() {
	defer func() { panic(recover()) }()
	explicit()
}

// TestPanicSite: a recovered panic records the function it came from,
// by name alone, the innermost frame outside the runtime: the runtime's
// own frames, which raise a nil dereference, an index out of range or an
// assignment to a nil map, are passed over, and a panic raised in a
// dependency, as strings raises one, names the dependency's function.
// Two panics of one value, from two functions, differ by it. A panic in a
// test's run, which runs on a goroutine of its own, records it as a call
// does.
func TestPanicSite(t *testing.T) {
	t.Parallel()
	const pkg = "github.com/sdboyer/hypercase."
	for _, c := range []struct {
		name string
		fn   func()
		site string
	}{
		{"nil dereference in eval", func() { (&evaluator{}).eval("A1") }, pkg + "(*evaluator).eval"},
		{"nil dereference in resolve", func() { (&resolver{}).resolve("total") }, pkg + "(*resolver).resolve"},
		{"explicit", explicit, pkg + "explicit"},
		{"index out of range", func() { indexed(2) }, pkg + "indexed"},
		{"nil map", assigned, pkg + "assigned"},
		{"in a dependency", func() { repeated() }, "strings.Repeat"},
		{"panicked again, in a deferred function", repanicked, pkg + "repanicked.func1"},
	} {
		t.Run(c.name, func(t *testing.T) {
			t.Parallel()
			if got := call(func(*called) { c.fn() }); !got.panicked || got.panicSite != c.site {
				t.Errorf("call: panicked %v, at %q; want at %q", got.panicked, got.panicSite, c.site)
			}
			if got := goRun(c.fn); !got.panicked || got.site != c.site {
				t.Errorf("goRun: panicked %v, at %q; want at %q", got.panicked, got.site, c.site)
			}
		})
	}
}

// TestPanicError: a panicked case's error.txt is the panic's value, then
// the function it came from, on a line of its own.
func TestPanicError(t *testing.T) {
	t.Parallel()
	out := call(func(*called) { (&evaluator{}).eval("A1") })
	want := "runtime error: invalid memory address or nil pointer dereference\nin github.com/sdboyer/hypercase.(*evaluator).eval\n"
	if got := string(panicError(out)); got != want {
		t.Errorf("error.txt is %q; want %q", got, want)
	}
}
