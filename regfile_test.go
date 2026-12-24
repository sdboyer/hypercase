package hypercase

import (
	"fmt"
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

// TestTypeNameSpelling: a registry's spelling of a Go type is Go's own %T
// spelling, reflect's String, which is how Go presents the type, so a generic
// type is spelled by its package's name and its arguments by their import
// paths.
func TestTypeNameSpelling(t *testing.T) {
	const want = "hypercase.nameBox[github.com/sdboyer/hypercase.nameRow]"
	if got := typeName(reflect.TypeFor[nameBox[nameRow]]()).Spelling; got != want || got != fmt.Sprintf("%T", nameBox[nameRow]{}) {
		t.Errorf("the spelling of nameBox[nameRow] is %q, want %q, Go's %%T spelling", got, want)
	}
}

// TestGoTypePath: a registry's path of a Go type is reflect's spelling of it,
// with each named type in it qualified by its package's import path, behind a
// pointer and in a map, an array, a channel, a function, a struct or an
// interface alike, as is each unexported method of an interface and each
// unexported field's name of a struct, so two packages' types of one name, such
// as text/template's and html/template's Template, have two paths, as do
// struct{ x int } declared in two packages, which reflect spells alike:
// reflect.StructOf declares the second as example.com/sheet would. Where each
// package in a type has an import path of one element, as time's, the path is
// reflect's spelling.
func TestGoTypePath(t *testing.T) {
	const pkg = "github.com/sdboyer/hypercase."
	here := reflect.TypeFor[struct{ x int }]()
	sheet := reflect.StructOf([]reflect.StructField{{Name: "x", PkgPath: "example.com/sheet", Type: reflect.TypeFor[int]()}})
	if here == sheet || here.String() != sheet.String() {
		t.Fatalf("struct{ x int } here and in example.com/sheet are the types %s and %s, want two types spelled alike", here, sheet)
	}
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
		{reflect.TypeFor[fs.FS](), "io/fs.FS"},
		{reflect.TypeFor[map[nameRow][]time.Time](), "map[" + pkg + "nameRow][]time.Time"},
		{reflect.TypeFor[chan (<-chan nameRow)](), "chan (<-chan " + pkg + "nameRow)"},
		{reflect.TypeFor[func() nameRow](), "func() " + pkg + "nameRow"},
		{reflect.TypeFor[func(int, ...time.Time) (nameRow, error)](), "func(int, ...time.Time) (" + pkg + "nameRow, error)"},
		{reflect.TypeFor[struct {
			A time.Time `json:"a.b" x:"c\"d.e"`
			b nameRow
			nameRow
			*time.Location
		}](), "struct { A time.Time \"json:\\\"a.b\\\" x:\\\"c\\\\\\\"d.e\\\"\"; " + pkg + "b " + pkg + "nameRow; " + pkg + "nameRow; *time.Location }"},
		{here, "struct { " + pkg + "x int }"},
		{sheet, "struct { example.com/sheet.x int }"},
		{reflect.TypeFor[interface {
			At(time.Time) nameRow
			m()
		}](), "interface { At(time.Time) " + pkg + "nameRow; " + pkg + "m() }"},
		{reflect.TypeFor[*nameBox[map[string]*nameRow]](), "*" + pkg + "nameBox[map[string]*" + pkg + "nameRow]"},
		{reflect.TypeFor[namePtr](), pkg + "namePtr"},
	} {
		if got := goTypePath(tt.t); got != tt.want {
			t.Errorf("goTypePath(%s) = %q, want %q", tt.t, got, tt.want)
		}
	}
	for _, typ := range []reflect.Type{
		reflect.TypeFor[int](),
		reflect.TypeFor[error](),
		reflect.TypeFor[**time.Time](),
		reflect.TypeFor[map[time.Month][]*time.Time](),
		reflect.TypeFor[[3]chan time.Duration](),
		reflect.TypeFor[chan (<-chan time.Time)](),
		reflect.TypeFor[chan<- time.Time](),
		reflect.TypeFor[<-chan time.Time](),
		reflect.TypeFor[func()](),
		reflect.TypeFor[func(int, ...time.Time) (time.Duration, error)](),
		reflect.TypeFor[struct{}](),
		reflect.TypeFor[struct {
			A time.Time `json:"a.b" x:"c\"d.e"`
			*time.Location
		}](),
		reflect.TypeFor[any](),
		reflect.TypeFor[interface{ At(time.Time) time.Month }](),
	} {
		if got := goTypePath(typ); got != typ.String() {
			t.Errorf("goTypePath(%s) = %q, want reflect's spelling", typ, got)
		}
	}
}
