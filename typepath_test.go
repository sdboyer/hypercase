package hypercase_test

import (
	"reflect"
	"testing"

	"github.com/sdboyer/hypercase"
)

// TestGoTypePathEmbedded records today's path of struct{ int }, whose
// embedded field's name, int, is unexported, so the struct declared in two
// packages is two types, which reflect spells alike. It is declared in
// hypercase's package and in its external tests' package, here, since
// reflect.StructOf refuses an embedded field with a package. Today both
// have the path struct { int }: telling them apart waits on hypercase#249.
func TestGoTypePathEmbedded(t *testing.T) {
	there, here := reflect.TypeFor[hypercase.EmbedsInt](), reflect.TypeFor[struct{ int }]()
	if there == here || there.String() != here.String() {
		t.Fatalf("struct{ int } in hypercase and here are the types %s and %s, want two types spelled alike", there, here)
	}
	for _, typ := range []reflect.Type{there, here} {
		// hypercase#249: the two types' paths are one.
		if got := hypercase.GoTypePath(typ); got != "struct { int }" {
			t.Errorf("goTypePath(%s) of the field of the package %s = %q, want %q", typ, typ.Field(0).PkgPath, got, "struct { int }")
		}
	}
}
