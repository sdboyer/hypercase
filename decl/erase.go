package decl

import (
	"io/fs"
	"reflect"

	"github.com/sdboyer/hypercase/internal/erase"
	"github.com/sdboyer/jenny"
)

func init() {
	erase.Of = of
}

// erasable is implemented by the generic declarations, and only by them.
type erasable interface{ erase() any }

func of(v any) (any, bool) {
	e, ok := v.(erasable)
	if !ok {
		return nil, false
	}
	return e.erase(), true
}

func (t Type[T]) erase() any {
	e := &erase.Type{
		Dir:         t.Dir,
		Description: t.Description,
		GoType:      reflect.TypeFor[T](),
		New:         func(view fs.FS) any { return T(struct{ fs.FS }{view}) },
	}
	for _, tr := range t.Perturbations {
		e.Perturbations = append(e.Perturbations, tr.erase().(*erase.Perturbation))
	}
	return e
}

func (t Perturbation[T]) erase() any {
	e := &erase.Perturbation{
		Name:        t.Name,
		Description: t.Description,
		GoType:      reflect.TypeFor[T](),
	}
	for _, p := range t.Gives {
		e.Gives = append(e.Gives, erase.Property(p))
	}
	for _, p := range t.Keeps {
		e.Keeps = append(e.Keeps, erase.Property(p))
	}
	if t.Probe != nil {
		probe := t.Probe
		e.Probe = func(view fs.FS) (string, bool) { return probe(T(struct{ fs.FS }{view})) }
	}
	if !reflect.ValueOf(t.Jenny).IsZero() {
		j := t.Jenny
		e.Generate = func(view fs.FS) (*jenny.FS, error) { return j.GenerateFS(T(struct{ fs.FS }{view})) }
	}
	return e
}
