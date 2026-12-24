package hypercase

import (
	htmltemplate "html/template"
	"io/fs"
	"reflect"
	"testing"
	"text/template"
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

// TestGoTypePath: a registry's path of a Go type is reflect's spelling of
// it, with each named type in it qualified by its package's import path,
// behind a pointer and in a map, an array, a channel, a function, a struct
// or an interface alike, as is each unexported method of an interface, so
// two packages' types of one name, such as text/template's and
// html/template's Template, have two paths. It differs from reflect's
// spelling in those qualifiers alone, so unqualified gives one name of
// both.
func TestGoTypePath(t *testing.T) {
	const pkg = "github.com/sdboyer/hypercase."
	for _, tt := range []struct {
		t    reflect.Type
		want string
	}{
		{reflect.TypeFor[map[string]*template.Template](), "map[string]*text/template.Template"},
		{reflect.TypeFor[map[string]*htmltemplate.Template](), "map[string]*html/template.Template"},
		{reflect.TypeFor[[2]template.Template](), "[2]text/template.Template"},
		{reflect.TypeFor[[2]htmltemplate.Template](), "[2]html/template.Template"},
		{reflect.TypeFor[nameRow](), pkg + "nameRow"},
		{reflect.TypeFor[**nameRow](), "**" + pkg + "nameRow"},
		{reflect.TypeFor[[]nameRow](), "[]" + pkg + "nameRow"},
		{reflect.TypeFor[int](), "int"},
		{reflect.TypeFor[error](), "error"},
		{reflect.TypeFor[fs.FS](), "io/fs.FS"},
		{reflect.TypeFor[map[nameRow][]time.Time](), "map[" + pkg + "nameRow][]time.Time"},
		{reflect.TypeFor[chan (<-chan nameRow)](), "chan (<-chan " + pkg + "nameRow)"},
		{reflect.TypeFor[chan<- time.Time](), "chan<- time.Time"},
		{reflect.TypeFor[<-chan time.Time](), "<-chan time.Time"},
		{reflect.TypeFor[chan time.Time](), "chan time.Time"},
		{reflect.TypeFor[func()](), "func()"},
		{reflect.TypeFor[func() nameRow](), "func() " + pkg + "nameRow"},
		{reflect.TypeFor[func(int, ...time.Time) (nameRow, error)](), "func(int, ...time.Time) (" + pkg + "nameRow, error)"},
		{reflect.TypeFor[struct{}](), "struct {}"},
		{reflect.TypeFor[struct {
			A time.Time `json:"a.b" x:"c\"d.e"`
			b nameRow
			nameRow
			*time.Location
		}](), "struct { A time.Time \"json:\\\"a.b\\\" x:\\\"c\\\\\\\"d.e\\\"\"; b " + pkg + "nameRow; " + pkg + "nameRow; *time.Location }"},
		{reflect.TypeFor[any](), "interface {}"},
		{reflect.TypeFor[interface {
			At(time.Time) nameRow
			m()
		}](), "interface { At(time.Time) " + pkg + "nameRow; " + pkg + "m() }"},
		{reflect.TypeFor[*nameBox[map[string]*nameRow]](), "*" + pkg + "nameBox[map[string]*" + pkg + "nameRow]"},
		{reflect.TypeFor[namePtr](), pkg + "namePtr"},
	} {
		got := goTypePath(tt.t)
		if got != tt.want {
			t.Errorf("goTypePath(%s) = %q, want %q", tt.t, got, tt.want)
		}
		if u, want := unqualified(got), unqualified(tt.t.String()); u != want {
			t.Errorf("unqualified(goTypePath(%s)) = %q, want %q, as of reflect's spelling", tt.t, u, want)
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
		{"map[sheet.Key][]*sheet.Row", "map[Key][]*Row"},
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
