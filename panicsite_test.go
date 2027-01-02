package hypercase

import (
	"reflect"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/cells.v2"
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

// summed indexes past its slice's end in a closure, in a function the
// compiler inlines, with its closure, into its caller.
func summed(cells []int) int {
	at := func(i int) int { return cells[i] }
	return at(0) + at(5)
}

// nested panics in a closure in a closure.
func nested() {
	func() {
		func() { panic("a cycle through A1") }()
	}()
}

// deferred closes a closed channel in a defer statement, a panic the
// runtime raises in the call the compiler writes for the statement, which
// the stack leaves out.
func deferred() {
	ch := make(chan int)
	defer close(ch)
	close(ch)
}

// deferredPanic panics in its second defer statement. The call the
// compiler writes for the statement, deferredPanic.deferwrap2, panics
// itself, so the stack has it.
func deferredPanic() {
	ch := make(chan int)
	defer close(ch)
	defer panic("a cycle through A1")
}

// ranged panics in the body of a loop over a function, which the compiler
// makes a function of its own.
func ranged() {
	for range once {
		panic("a cycle through A1")
	}
}

// once is an iterator that yields once.
func once(yield func() bool) { yield() }

// parsed panics in a closure in a package-level variable's initializer.
var parsed = func() { panic("a cycle through A1") }

// func1 is named as the compiler names a closure, and is none.
func func1() { panic("a cycle through A1") }

// TestPanicSite: a recovered panic records the function it came from, by
// name alone, the innermost frame outside the runtime: the runtime's own
// frames, which raise a nil dereference, an index out of range or an
// assignment to a nil map, are passed over, and a panic raised in a
// dependency, as strings raises one, names the dependency's function. Two
// panics of one value, from two functions, differ by it. A closure's panic
// names the function the closure is written in, as the compiler inlined it
// here; TestEnclosing checks the names it gives a closure inlined and not.
// So does a panic in a deferred call, or a deferred panic, or one in the
// body of a loop over a function. A panic in a test's run, which runs on a
// goroutine of its own, records it as a call does.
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
		{"panicked again, in a deferred function", repanicked, pkg + "repanicked"},
		{"in a closure, inlined", func() { summed([]int{1}) }, pkg + "summed"},
		{"in a closure in a closure", nested, pkg + "nested"},
		{"in a deferred call", deferred, pkg + "deferred"},
		{"a deferred panic", deferredPanic, pkg + "deferredPanic"},
		{"in a loop over a function", ranged, pkg + "ranged"},
		{"in a package-level closure", parsed, pkg + "init"},
		{"named as a closure", func1, pkg + "func1"},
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

// TestPanicSiteOfAStdHelper: a panic the runtime raises in a function of
// its own linked into the standard library, under a package's name, names
// that function, today (#338): an assignment to a nil map through
// reflect.Value.SetMapIndex names a helper of reflect's, whose name can
// change with a Go release, not SetMapIndex or its caller. Rust: none,
// since Rust passes over its standard library.
func TestPanicSiteOfAStdHelper(t *testing.T) {
	t.Parallel()
	setCell := func() {
		reflect.ValueOf(map[string]int(nil)).SetMapIndex(reflect.ValueOf("A1"), reflect.ValueOf(1))
	}
	got := call(func(*called) { setCell() })
	if !got.panicked || !strings.HasPrefix(got.panicSite, "reflect.") || strings.Contains(got.panicSite, "SetMapIndex") {
		t.Errorf("panicked %v, at %q; want at a helper of reflect's, not SetMapIndex", got.panicked, got.panicSite)
	}
}

// TestPanicSiteInADottedPackage: a function named as the compiler names a
// defer statement's call, in a package whose path's last element has a
// dot, is named as it is, not cut to its package's path: a symbol spells
// that dot %2e, so the name has no dot after its last slash but the one
// before the function. Rust: none, since a crate's name has no dot.
func TestPanicSiteInADottedPackage(t *testing.T) {
	t.Parallel()
	const want = "github.com/sdboyer/hypercase/internal/cells%2ev2.deferwrap1"
	if got := call(func(*called) { cells.Eval() }); !got.panicked || got.panicSite != want {
		t.Errorf("call: panicked %v, at %q; want at %q", got.panicked, got.panicSite, want)
	}
	if got := goRun(cells.Eval); !got.panicked || got.site != want {
		t.Errorf("goRun: panicked %v, at %q; want at %q", got.panicked, got.site, want)
	}
}

// TestEnclosing: a closure's name gives the function it is written in, as
// does the name of the function the compiler makes of the body of a loop
// over a function, or writes for a defer statement. Any other name is kept
// as it is, as is the name of a function named as one of those in a package
// whose path's last element has a dot, which a symbol spells %2e, as
// TestPanicSiteInADottedPackage reads from one. A method named as a closure
// is, func1 of a value receiver, is read as a closure, today (#334).
func TestEnclosing(t *testing.T) {
	t.Parallel()
	for _, c := range []struct{ name, want string }{
		{"example.com/sheets.(*evaluator).eval", "example.com/sheets.(*evaluator).eval"},
		{"example.com/sheets.(*evaluator).eval.func1", "example.com/sheets.(*evaluator).eval"},
		{"example.com/sheets.eval.1", "example.com/sheets.eval"},
		{"example.com/sheets.eval.func1.2", "example.com/sheets.eval"},
		{"example.com/sheets.eval.func1.func2", "example.com/sheets.eval"},
		{"example.com/sheets.init.func3", "example.com/sheets.init"},
		{"example.com/sheets.func1", "example.com/sheets.func1"},
		{"example.com/sheets.Map[...].func1", "example.com/sheets.Map[...]"},
		{"example.com/sheets.Sheet.Eval-fm", "example.com/sheets.Sheet.Eval-fm"},
		{"example.com/sheets%2ev2.eval.func1", "example.com/sheets%2ev2.eval"},
		{"main.main.func1", "main.main"},
		{"example.com/sheets.eval-range1", "example.com/sheets.eval"},
		{"example.com/sheets.eval-range1-range2", "example.com/sheets.eval"},
		{"example.com/sheets.eval.func1-range1.func2", "example.com/sheets.eval"},
		{"example.com/sheets-range1.eval", "example.com/sheets-range1.eval"},
		{"example.com/sheets.eval.deferwrap2", "example.com/sheets.eval"},
		{"example.com/sheets.eval.func1.deferwrap1", "example.com/sheets.eval"},
		{"example.com/sheets.deferwrap1", "example.com/sheets.deferwrap1"},
		{"example.com/sheets/cells%2ev2.deferwrap1", "example.com/sheets/cells%2ev2.deferwrap1"},
		{"example%2ecom.func1", "example%2ecom.func1"},
		{"example.com/sheets.Evaluator.func1", "example.com/sheets.Evaluator"},
		{"strings.Repeat", "strings.Repeat"},
	} {
		if got := enclosing(c.name); got != c.want {
			t.Errorf("enclosing(%q) is %q; want %q", c.name, got, c.want)
		}
	}
}

// TestInRuntime: a function is the runtime's when its package is runtime,
// or one under internal/runtime/, and not where a package's path starts
// with runtime. as a domain's can. Rust: in_std_by_crate_trait_and_type.
func TestInRuntime(t *testing.T) {
	t.Parallel()
	for _, c := range []struct {
		function string
		want     bool
	}{
		{"runtime.gopanic", true},
		{"runtime.(*mheap).alloc", true},
		{"runtime.panicmem", true},
		{"runtime.find[example.com/sheets.Cell]", true},
		{"internal/runtime/atomic.Load", true},
		{"internal/runtime/maps.(*Map).getWithKeySmall", true},
		{"runtime.example.com/sheets.eval", false},
		{"runtime%2eexample%2ecom.eval", false},
		{"example.com/runtime.eval", false},
		{"example.com/internal/runtime/cells.eval", false},
		{"runtime/debug.Stack", false},
		{"runtimes.eval", false},
	} {
		if got := inRuntime(c.function); got != c.want {
			t.Errorf("inRuntime(%q) is %v; want %v", c.function, got, c.want)
		}
	}
}

// TestPanicError: a panicked hypercase's error.txt is the panic's value,
// then the function it came from, on a line of its own.
func TestPanicError(t *testing.T) {
	t.Parallel()
	out := call(func(*called) { (&evaluator{}).eval("A1") })
	want := "runtime error: invalid memory address or nil pointer dereference\nin github.com/sdboyer/hypercase.(*evaluator).eval\n"
	if got := string(panicError(out)); got != want {
		t.Errorf("error.txt is %q; want %q", got, want)
	}
}
