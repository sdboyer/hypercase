package hypercase

import (
	"io/fs"
	"reflect"
	"testing"
	"time"
)

// Types of the package, which reflect qualifies by its name, hypercase,
// and, in a generic type's arguments, by its import path,
// github.com/sdboyer/hypercase.
type (
	nameRow        struct{}
	nameBox[T any] struct{ v T }
	namePtr        *nameRow
)

// TestOwnName: a registry names a Go type by its own name: through any
// pointer that has no name of its own, its name as written, without what
// qualifies it, in a generic type's arguments too, where reflect spells
// each by its package's import path. A type with no name of its own is
// Go's spelling of it, with each type in it unqualified: a variadic
// parameter keeps its ..., and a struct tag is kept as it is, dots and
// escaped quotes included. A pointer type with a name of its own keeps
// its name.
func TestOwnName(t *testing.T) {
	for _, tt := range []struct {
		t    reflect.Type
		want string
	}{
		{reflect.TypeFor[nameRow](), "nameRow"},
		{reflect.TypeFor[*nameRow](), "nameRow"},
		{reflect.TypeFor[**nameRow](), "nameRow"},
		{reflect.TypeFor[fs.FS](), "FS"},
		{reflect.TypeFor[int](), "int"},
		{reflect.TypeFor[[]*nameRow](), "[]*nameRow"},
		{reflect.TypeFor[*[]nameRow](), "[]nameRow"},
		{reflect.TypeFor[[3]nameRow](), "[3]nameRow"},
		{reflect.TypeFor[map[string]time.Time](), "map[string]Time"},
		{reflect.TypeFor[<-chan time.Time](), "<-chan Time"},
		{reflect.TypeFor[func(...time.Time) (int, error)](), "func(...Time) (int, error)"},
		{reflect.TypeFor[interface{ At(time.Time) }](), "interface { At(Time) }"},
		{reflect.TypeFor[struct {
			A time.Time `json:"a.b" x:"c\"d.e"`
		}](), "struct { A Time \"json:\\\"a.b\\\" x:\\\"c\\\\\\\"d.e\\\"\" }"},
		{reflect.TypeFor[nameBox[nameRow]](), "nameBox[nameRow]"},
		{reflect.TypeFor[*nameBox[map[string]*nameRow]](), "nameBox[map[string]*nameRow]"},
		{reflect.TypeFor[nameBox[nameBox[time.Time]]](), "nameBox[nameBox[Time]]"},
		{reflect.TypeFor[namePtr](), "namePtr"},
		{reflect.TypeFor[*namePtr](), "namePtr"},
	} {
		if got := ownName(tt.t); got != tt.want {
			t.Errorf("ownName(%s) = %q, want %q", tt.t, got, tt.want)
		}
	}
}

// TestUnqualified: unqualified leaves out a qualifier of each run of the
// characters of identifiers and import paths, keeping what follows its last
// dot, whatever the path's characters: a dot, a hyphen, a tilde, a percent
// escape or a version element. What isn't such a run is kept as it is.
func TestUnqualified(t *testing.T) {
	for _, tt := range []struct{ in, want string }{
		{"sheet.Row", "Row"},
		{"Box[example.com/x-y.v2/sub~1.Row]", "Box[Row]"},
		{"Box[example.com/a%2eb.Row,example.com/c.Col]", "Box[Row,Col]"},
		{"map[sheet.Cell][]*sheet.Row", "map[Cell][]*Row"},
		{"func(...sheet.Row)", "func(...Row)"},
		{`struct { A int "a\"b.c" }`, `struct { A int "a\"b.c" }`},
		{"Row", "Row"},
		{"", ""},
	} {
		if got := unqualified(tt.in); got != tt.want {
			t.Errorf("unqualified(%q) = %q, want %q", tt.in, got, tt.want)
		}
	}
}
