package hypercase

import (
	"bytes"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strconv"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/tempwrite"
)

// ownRegistry is what the package registered, as its registry records it.
func (r *runner) ownRegistry() registry.Registry {
	g := registry.Registry{
		CorpusRoot:  r.rootAt,
		TestFiles:   []string{introot.TestFiles},
		Update:      r.ownUpdate(),
		RootPackage: r.rootPackage,
		Codes:       r.codes != nil,
		Positions:   r.positions != nil,
	}
	for _, l := range r.issueLinks {
		g.IssueLinks = append(g.IssueLinks, registry.IssueLink{Pattern: l.Pattern, URL: l.URL})
	}
	for _, p := range r.flaws {
		g.Flaws = append(g.Flaws, registry.Flaw{Name: p.Name, Description: p.Description})
	}
	for _, p := range r.properties {
		g.Properties = append(g.Properties, registry.Property{Name: p.Name, Description: p.Description})
	}
	for _, ct := range r.formats {
		rt := registry.Format{Dir: ct.dir, Description: ct.description, Type: typeName(ct.goType)}
		for _, tr := range ct.perturbations {
			rt.Perturbations = append(rt.Perturbations, registry.Perturbation{
				Name:        tr.name,
				Description: tr.description,
				Gives:       flawNames(tr.gives),
				Keeps:       flawNames(tr.keeps),
				Probe:       tr.probe != nil,
				Owned:       r.owned[tr],
			})
		}
		g.Formats = append(g.Formats, rt)
	}
	for _, l := range r.morphisms {
		g.Morphisms = append(g.Morphisms, registry.Morphism{
			Name:         l.name,
			Description:  l.description,
			Input:        typeName(l.in),
			Product:      typeName(l.out),
			Owned:        l.owned,
			File:         l.file,
			Corpora:      r.corpora[l.name],
			Paths:        r.paths[l.name],
			Outputs:      registryOutputs(l.outputs),
			ProductFiles: registryOutputs(l.product),
		})
	}
	for _, c := range r.tests {
		if c.morphism != nil {
			continue
		}
		consumes := typeName(c.consumes)
		if c.corpus != "" {
			consumes.Spelling = registry.RawInput
		}
		s := registry.Suite{
			Name:        c.name,
			Description: c.description,
			Consumes:    consumes,
			Corpora:     r.corpora[c.name],
			Paths:       r.paths[c.name],
			Probe:       new(c.probe != nil),
			Outputs:     registryOutputs(c.outputs),
		}
		if cl := c.classifier; cl != nil {
			s.Classifier = &registry.Classifier{Name: cl.name, Description: cl.description}
		}
		g.Suites = append(g.Suites, s)
	}
	for _, c := range r.checks {
		e := registry.Check{Name: c.Name, Description: c.Description}
		if c.hypothesis != nil {
			e.Hypothesis = c.hypothesis.entry(r)
		}
		if cl := c.crossCheck; cl != nil {
			e.CrossCheck = &registry.CrossCheck{Tests: cl.tests, Files: cl.files}
		}
		g.Checks = append(g.Checks, e)
	}
	return g
}

func registryOutputs(os []decl.Output) []registry.Output {
	var out []registry.Output
	for _, o := range os {
		out = append(out, registry.Output{Pattern: o.Pattern, Description: o.Description, Inputs: recordedInputs[stated(o.Inputs)]})
	}
	return out
}

// recordedInputs is what a registry records of each statement an Inputs
// makes. Registration refuses statesOther.
var recordedInputs = map[statement]string{
	statesNone:      registry.InputsNone,
	statesFunc:      registry.InputsFunc,
	statesAll:       registry.InputsAll,
	statesPositions: registry.InputsPositions,
}

func flawNames(ps []decl.Flaw) []string {
	var names []string
	for _, p := range ps {
		names = append(names, p.Name)
	}
	return names
}

// typeName names a Go type as a registry records it: its spelling, as
// reflect spells it, and its full path, as goTypePath gives it.
func typeName(t reflect.Type) registry.TypeName {
	// Go's own %T spelling, as Go presents a type: generic arguments by path.
	return registry.TypeName{Spelling: t.String(), Path: goTypePath(t)}
}

// goTypePath names a Go type in full, so two packages' types of one name
// differ: as reflect spells it, but with each named type in it qualified by
// its package's import path, where reflect qualifies it by its package's
// name, and each unexported method of an interface and each unexported field
// of a struct in it qualified by its package's import path too, where
// reflect leaves them unqualified. A predeclared type has no package, and a
// generic type's name spells its type arguments by their import paths
// already.
func goTypePath(t reflect.Type) string {
	switch {
	case t.Name() != "" && t.PkgPath() != "":
		return t.PkgPath() + "." + t.Name()
	case t.Name() != "":
		return t.Name()
	}
	switch t.Kind() {
	case reflect.Pointer:
		return "*" + goTypePath(t.Elem())
	case reflect.Slice:
		return "[]" + goTypePath(t.Elem())
	case reflect.Array:
		return "[" + strconv.Itoa(t.Len()) + "]" + goTypePath(t.Elem())
	case reflect.Map:
		return "map[" + goTypePath(t.Key()) + "]" + goTypePath(t.Elem())
	case reflect.Chan:
		switch e := t.Elem(); {
		case t.ChanDir() == reflect.RecvDir:
			return "<-chan " + goTypePath(e)
		case t.ChanDir() == reflect.SendDir:
			return "chan<- " + goTypePath(e)
		case e.Name() == "" && e.Kind() == reflect.Chan && e.ChanDir() == reflect.RecvDir:
			// chan <-chan T would read as chan<- chan T.
			return "chan (" + goTypePath(e) + ")"
		}
		return "chan " + goTypePath(t.Elem())
	case reflect.Func:
		return "func" + goSignature(t)
	case reflect.Struct:
		if t.NumField() == 0 {
			return "struct {}"
		}
		var fs []string
		for i := range t.NumField() {
			f := t.Field(i)
			s := goTypePath(f.Type)
			if !f.Anonymous {
				n := f.Name
				if f.PkgPath != "" {
					n = f.PkgPath + "." + n
				}
				s = n + " " + s
			}
			if f.Tag != "" {
				s += " " + strconv.Quote(string(f.Tag))
			}
			fs = append(fs, s)
		}
		return "struct { " + strings.Join(fs, "; ") + " }"
	case reflect.Interface:
		if t.NumMethod() == 0 {
			return "interface {}"
		}
		var ms []string
		for i := range t.NumMethod() {
			m := t.Method(i)
			n := m.Name
			if m.PkgPath != "" {
				n = m.PkgPath + "." + n
			}
			ms = append(ms, n+goSignature(m.Type))
		}
		return "interface { " + strings.Join(ms, "; ") + " }"
	}
	panic("hypercase: goTypePath of a type of the kind " + t.Kind().String() + ", which has no name")
}

// goSignature is a function type's parameters and results, as goTypePath
// spells them after func: "(int, ...T) (U, error)".
func goSignature(t reflect.Type) string {
	var in []string
	for i := range t.NumIn() {
		if p := t.In(i); t.IsVariadic() && i == t.NumIn()-1 {
			in = append(in, "..."+goTypePath(p.Elem()))
		} else {
			in = append(in, goTypePath(p))
		}
	}
	s := "(" + strings.Join(in, ", ") + ")"
	switch t.NumOut() {
	case 0:
		return s
	case 1:
		return s + " " + goTypePath(t.Out(0))
	}
	var out []string
	for i := range t.NumOut() {
		out = append(out, goTypePath(t.Out(i)))
	}
	return s + " (" + strings.Join(out, ", ") + ")"
}

// checkRegistry compares the package's registry, at the top of its
// repository at testdata/hypercase/go/, named by the package's path from
// there, with what it registered, like a golden, and an update writes it.
// In an update, a temp file of its own registry beside it, left by a write
// that was cut short, fails the run, and another package's temp file there is
// passed over, since it may be a write still running. A normal run's
// reading of the registries refuses every temp file there. A package's
// first update makes its harness directory with the registry in it, as
// tempwrite.UnsyncedWithDir writes it, so another package's update, which
// reads the registries as it runs, never finds the harness directory
// without its registry, which every reader refuses. In an update, the temp
// directory of its own harness directory, beside it, left by a first
// update that was cut short, fails the run as its registry's temp file
// does.
func (r *runner) checkRegistry(t *testing.T) {
	t.Helper()
	p := filepath.Join(r.top, filepath.FromSlash(registry.PathOf(lang.Go, r.pkgAt)))
	dir := filepath.Dir(p)
	if r.update {
		entries, err := os.ReadDir(dir)
		if err != nil && !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("reading %s: %v", r.rel(dir), err)
		}
		for _, e := range entries {
			if archive.IsTempOf(e.Name(), filepath.Base(p)) {
				t.Errorf("%s is a temp file left by a write that was cut short.\nDelete it.", r.rel(filepath.Join(dir, e.Name())))
			}
		}
		langDir := filepath.Dir(dir)
		entries, err = os.ReadDir(langDir)
		if err != nil && !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("reading %s: %v", r.rel(langDir), err)
		}
		for _, e := range entries {
			if archive.IsTempOf(e.Name(), filepath.Base(dir)) {
				t.Errorf("%s is a temp file left by a write that was cut short.\nDelete it.", r.rel(filepath.Join(langDir, e.Name())))
			}
		}
	}
	want := r.ownRegistry().Marshal()
	got, err := os.ReadFile(p)
	if err != nil && !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("reading %s: %v", r.rel(p), err)
		return
	}
	if r.update {
		if err == nil && bytes.Equal(got, want) {
			return
		}
		if err := tempwrite.UnsyncedWithDir(p, want); err != nil {
			t.Errorf("writing %s: %v", r.rel(p), err)
		}
		return
	}
	switch {
	case err != nil:
		t.Errorf("%s is missing. It records what the package registers, for tools and for the root-package check.\nRun %s to write it.", r.rel(p), r.updateCmd())
	case !bytes.Equal(got, want):
		t.Errorf("%s differs from what the package registers (-committed +registered):\n%s\nRun %s to write it, and read the diff before committing.", r.rel(p), strings.TrimSuffix(diff.Lines(got, want), "\n"), r.updateCmd())
	}
}
