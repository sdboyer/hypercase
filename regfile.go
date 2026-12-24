package hypercase

import (
	"bytes"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// ownRegistry is what the package registered, as its registry records it.
func (r *runner) ownRegistry() registry.Registry {
	g := registry.Registry{
		Harness:     r.harness,
		TestFiles:   []string{introot.TestFiles},
		UpdateVar:   r.updateVar,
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
	for _, ct := range r.types {
		rt := registry.Type{Dir: ct.dir, Description: ct.description, GoType: goTypeName(ct.goType)}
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
		g.Types = append(g.Types, rt)
	}
	for _, l := range r.converters {
		g.Converters = append(g.Converters, registry.Converter{
			Name:         l.name,
			Description:  l.description,
			Input:        goTypeName(l.in),
			Product:      goTypeName(l.out),
			Owned:        l.owned,
			File:         l.file,
			Corpora:      r.corpora[l.name],
			Paths:        r.paths[l.name],
			Outputs:      registryOutputs(l.outputs),
			ProductFiles: registryOutputs(l.product),
		})
	}
	for _, c := range r.tests {
		if c.converter != nil {
			continue
		}
		consumes := goTypeName(c.consumes)
		if c.corpus != "" {
			consumes = registry.RawInput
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

// goTypeName names a Go type by its package's import path and its name, so
// two packages' types of one name differ.
func goTypeName(t reflect.Type) string {
	switch {
	case t.Name() != "" && t.PkgPath() != "":
		return t.PkgPath() + "." + t.Name()
	case t.Kind() == reflect.Pointer:
		return "*" + goTypeName(t.Elem())
	case t.Kind() == reflect.Slice:
		return "[]" + goTypeName(t.Elem())
	}
	return t.String()
}

// checkRegistry compares the package's registry, under the corpus root at
// testdata/hypercase/go/, named by the package's path from there, with
// what it registered, like a golden, and an update writes it. In an
// update, a temp file of its own registry beside it, left by a write that
// was cut short, fails the run, and another harness's temp file there is
// passed over, since it may be a write still running. A normal run's
// reading of the registries refuses every temp file there.
func (r *runner) checkRegistry(t *testing.T) {
	t.Helper()
	p := filepath.Join(r.corpusRoot, filepath.FromSlash(registry.PathOf(lang.Go, r.harness)))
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
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Errorf("writing %s: %v", r.rel(p), err)
			return
		}
		if err := archive.WriteFile(p, want); err != nil {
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
