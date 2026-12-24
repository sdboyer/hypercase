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
	"unicode"
	"unicode/utf8"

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
		Lang:        lang.Go,
		Harness:     r.pkg,
		TestFiles:   []string{introot.TestFiles},
		UpdateVar:   r.updateVar,
		CorpusRoot:  r.root,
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
		rt := registry.Type{Dir: ct.dir, Description: ct.description, Type: typeName(ct.goType)}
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
		if c.converter != nil {
			continue
		}
		consumes := typeName(c.consumes)
		if c.corpus != "" {
			consumes.Name = registry.RawInput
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

// typeName names a Go type as a registry does: by its own name, as
// ownName gives it, and by its path in full, as goTypePath gives it.
func typeName(t reflect.Type) registry.TypeName {
	return registry.TypeName{Name: ownName(t), Path: goTypePath(t)}
}

// ownName is a Go type's own name, as a registry names it: through any
// pointer, its name as written, without its package's path, or, for a type
// with no name of its own, Go's spelling of it with what qualifies each
// type in it left out, as []*Row or map[string]Row. reflect spells a
// generic type's arguments only in its name's text, by their packages'
// paths, so the name is reflect's spelling of the type less those
// qualifiers, as unqualified leaves them out.
func ownName(t reflect.Type) string {
	for t.Kind() == reflect.Pointer && t.Name() == "" {
		t = t.Elem()
	}
	return unqualified(t.String())
}

// unqualified leaves out what qualifies each type in s, reflect's spelling
// of a type: a package's name, as in sheet.Row, or, in a generic type's
// arguments, its import path, as in example.com/sheet.Row. A qualified
// type is a run of the characters of import paths and identifiers ending
// in a dot and the type's name, so of each such run it keeps what follows
// the last dot. A variadic parameter's ... starts no qualifier, and a
// struct tag, quoted, is kept as it is.
func unqualified(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); {
		r, n := utf8.DecodeRuneInString(s[i:])
		switch {
		case r == '"':
			j := i + 1
			for j < len(s) && s[j] != '"' {
				if s[j] == '\\' {
					j++
				}
				j++
			}
			j = min(j+1, len(s))
			b.WriteString(s[i:j])
			i = j
		case strings.HasPrefix(s[i:], "..."):
			b.WriteString("...")
			i += 3
		case qualifierRune(r):
			j := i
			for j < len(s) {
				r, n := utf8.DecodeRuneInString(s[j:])
				if !qualifierRune(r) {
					break
				}
				j += n
			}
			run := s[i:j]
			b.WriteString(run[strings.LastIndexByte(run, '.')+1:])
			i = j
		default:
			b.WriteString(s[i : i+n])
			i += n
		}
	}
	return b.String()
}

// qualifierRune reports whether r is a character of an identifier, or of
// an import path, as reflect spells one: a letter, a digit, or one of
// _.~%+-/.
func qualifierRune(r rune) bool {
	return unicode.IsLetter(r) || unicode.IsDigit(r) || strings.ContainsRune("_.~%+-/", r)
}

// goTypePath names a Go type in full, so two packages' types of one name
// differ: as reflect spells it, but with each named type in it, and each
// unexported method of an interface in it, qualified by its package's
// import path, where reflect qualifies one by its package's name. A
// predeclared type has no package, and a generic type's name spells its
// type arguments by their import paths already.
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
				s = f.Name + " " + s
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

// refuseOther reports whether the package's registry, testdata/
// hypercase.json, is another language's hypercase's, or may be, and fails
// the run if so: a directory has one language's registry, so the run
// writes nothing. A registry whose head Peek can't read may be another
// language's, so the run refuses it too. A registry that is missing, or
// whose file can't be read, is checkRegistry's to report.
func (r *runner) refuseOther(t *testing.T) bool {
	t.Helper()
	p := r.abs(registry.PathOf(r.pkg))
	data, err := os.ReadFile(p)
	if err != nil {
		return false
	}
	h, err := registry.Peek(data)
	switch {
	case err != nil:
		t.Errorf("%s can't be read: %v. The run can't tell which language's hypercase wrote it, so it writes nothing.\nIf it is the package's own registry, damaged, delete it, then run %s to write it again.", r.rel(p), err, r.updateCmd())
		return true
	case h.Lang == "" || h.Lang == lang.Go:
		return false
	}
	t.Errorf("%s is a %s registry, and a directory has one language's registry, so the run writes nothing.\nMove the package, or the %s harness, to a directory of its own.", r.rel(p), h.Lang, h.Lang)
	return true
}

// checkRegistry compares the package's registry, testdata/hypercase.json,
// with what it registered, like a golden, and an update writes it. A temp
// file beside it, left by a write that was cut short, fails every run.
func (r *runner) checkRegistry(t *testing.T) {
	t.Helper()
	dir := r.abs(r.pkg.Testdata())
	entries, err := os.ReadDir(dir)
	if err != nil && !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("reading %s: %v", r.rel(dir), err)
	}
	for _, e := range entries {
		if archive.IsTemp(e.Name()) {
			t.Errorf("%s is a temp file left by a write that was cut short.\nDelete it.", r.rel(filepath.Join(dir, e.Name())))
		}
	}
	p := r.abs(registry.PathOf(r.pkg))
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
