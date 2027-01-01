package hypercase

import (
	"encoding/json"
	"fmt"
	"io/fs"
	"os"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// The self-tests run a child with reverseEnv set to 1 to run each input's
// hypercases in reverse test-name order.
const reverseEnv = "HYPERCASE_SELFTEST_REVERSE"

// The self-tests run a child with observeEnv set to a file's path to have
// it append, one JSON object to a line, each hypercase's result and fate, and
// each note's closing: the records TestClosings reads.
const observeEnv = "HYPERCASE_SELFTEST_OBSERVE"

func init() {
	reverseHypercases = os.Getenv(reverseEnv) == "1"
	if p := os.Getenv(observeEnv); p != "" {
		observeTo(p)
	}
}

// Claims are what a closing claims the update does, as an Observed
// records them.
type Claims = claims

// GoTypePath is goTypePath, for the external tests.
var GoTypePath = goTypePath

// EmbedsInt is struct{ int } as package hypercase declares it.
type EmbedsInt = struct{ int }

// An Observed is one record of a child's run: a hypercase's result and fate,
// a note's closing, or a run of a morphism's function.
type Observed struct {
	Record string `json:"record"` // "hypercase", "note" or "morphism"
	Update bool   `json:"update"`
	Pkg    string `json:"pkg"` // the package's directory, from the module root
	Input  string `json:"input"`
	Prefix string `json:"prefix"` // what the input's sections' names start with
	Test   string `json:"test"`   // "" for a note of a variant about no one hypercase

	// A hypercase's.
	Fate            string            `json:"fate,omitempty"` // as FateString words it
	Ran             bool              `json:"ran,omitempty"`
	Writable        bool              `json:"writable,omitempty"`
	Files           map[string]string `json:"files,omitempty"`
	Via             bool              `json:"via,omitempty"`
	Product         map[string]string `json:"product,omitempty"`
	MarkedWithFiles bool              `json:"markedWithFiles,omitempty"`
	// OnValue records that the hypercase ran on a value, View the files of the
	// input view the value comes from, Root those of the input's view,
	// and Path the file morphisms on the hypercase's path, the last first.
	OnValue bool              `json:"onValue,omitempty"`
	View    map[string]string `json:"view,omitempty"`
	Root    map[string]string `json:"root,omitempty"`
	Path    []string          `json:"path,omitempty"`
	// Failed records that the hypercase's test failed.
	Failed bool `json:"failed,omitempty"`

	// A note's.
	Kind    int    `json:"kind,omitempty"` // a noteKind, which NoteKinds names
	File    string `json:"file,omitempty"` // the section a note about one file is about
	Body    string `json:"body,omitempty"`
	Closing string `json:"closing,omitempty"`
	Default string `json:"default,omitempty"`
	// Form is "default" where the closing is the note's default, "staged"
	// where it says what the update does, and "cantTell".
	Form string `json:"form,omitempty"`
	// This is the hypercase's fate in this run, Claims what the closing claims,
	// and Declined records a note of a variant its perturbation declines.
	This     string  `json:"this,omitempty"`
	Claims   *Claims `json:"claims,omitempty"`
	Declined bool    `json:"declined,omitempty"`

	// A morphism's run: the morphism whose function ran on the input, and
	// whether it ran in a normal run's staging of the input as its update
	// stages it, not in the run itself.
	Morphism string `json:"morphism,omitempty"`
	AsUpdate bool   `json:"asUpdate,omitempty"`
}

// NoteKinds names each noteKind the package declares, by its value, as
// its constant's name less "about", with a lower-case first letter:
// aboutProbeFault is probeFault. The type checker finds them, so a kind
// the package adds is named with no table to keep.
func NoteKinds(t *testing.T) map[int]string {
	t.Helper()
	out := map[int]string{}
	for v, name := range loadSource(t).constants("noteKind") {
		rest, ok := strings.CutPrefix(name, "about")
		if !ok || rest == "" {
			t.Fatalf("the noteKind %s isn't named about<Kind>", name)
		}
		out[int(v)] = strings.ToLower(rest[:1]) + rest[1:]
	}
	return out
}

// FateVerbs are the first words of each kind of fate, the string
// constants fateWords words fates with, as the type checker finds them.
func FateVerbs(t *testing.T) []string {
	t.Helper()
	return loadSource(t).stringsUsedIn(t, "fateWords")
}

// FateString words a fate in an Observed, as fateWords does.
func FateString(f updateFate) string { return fateWords(f) }

// RootRefusal returns what Register panics with when a package passes dir
// to Root, or "" when Root takes it.
func RootRefusal(dir string) (refusal string) {
	defer func() {
		if v := recover(); v != nil {
			refusal = fmt.Sprint(v)
		}
	}()
	Root(dir).apply(&registrations{})
	return ""
}

func observeTo(path string) {
	var mu sync.Mutex
	// The file is opened once, and each record written whole with one
	// write, so a child that exits leaves every record it made.
	var f *os.File
	write := func(o Observed) {
		mu.Lock()
		defer mu.Unlock()
		data, err := json.Marshal(o)
		if err != nil {
			panic(err)
		}
		if f == nil {
			if f, err = os.OpenFile(path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644); err != nil {
				panic(err)
			}
		}
		if _, err := f.Write(append(data, '\n')); err != nil {
			panic(err)
		}
	}
	strs := func(m map[string][]byte) map[string]string {
		if m == nil {
			return nil
		}
		out := map[string]string{}
		for k, v := range m {
			out[k] = string(v)
		}
		return out
	}
	files := func(view fs.FS) map[string]string {
		if view == nil {
			return nil
		}
		paths, err := archive.Paths(view)
		if err != nil {
			panic(err)
		}
		out := map[string]string{}
		for _, p := range paths {
			data, err := fs.ReadFile(view, p)
			if err != nil {
				panic(err)
			}
			out[p] = string(data)
		}
		return out
	}
	observe.hypercase = func(c *anInput, test *aTest, res *hypercaseResult, failed bool) {
		r := c.state.r
		_, marked := c.gap(test.name)
		var path []string
		for typ := test.consumes; typ != c.state.plan.root.goType; {
			l := c.state.plan.producer[typ]
			if l.file {
				path = append(path, l.name)
			}
			typ = l.in
		}
		var view fs.FS
		if res.origin != nil {
			view = res.origin.view
		}
		write(Observed{
			Record: "hypercase", Update: r.update, Pkg: r.rel(r.pkgDir), Input: c.name, Prefix: c.id.Prefix(), Test: test.name,
			Fate: FateString(res.fate), Ran: res.ran, Writable: res.writable, Files: strs(res.files),
			Via: res.via, Product: strs(res.product), MarkedWithFiles: c.committed(test).markedWithFiles(marked),
			OnValue: res.onValue, View: files(view), Root: files(c.state.origin.view), Path: path, Failed: failed,
		})
	}
	observe.note = func(st *staging, n note, closing string, cl claims) {
		o := Observed{
			Record: "note", Update: st.r.update, Pkg: st.r.rel(st.r.pkgDir), Input: st.c.name, Prefix: st.c.id.Prefix(),
			Kind: int(n.kind), File: n.file, Body: n.body, Closing: closing, Default: st.text(n, n.def), MarkedWithFiles: st.markedWithFiles,
			Claims: &cl, Declined: st.declined,
		}
		if st.test != nil {
			o.Test, o.This, o.Ran = st.test.name, FateString(st.this), st.ran
		}
		switch {
		case cl.CantTell != "":
			o.Form = "cantTell"
		case cl.Does != "":
			o.Form = "staged"
		default:
			o.Form = "default"
		}
		write(o)
	}
	observe.morphism = func(s *inputState, l *morphism) {
		r := s.r
		write(Observed{
			Record: "morphism", Update: r.update, Pkg: r.rel(r.pkgDir), Input: s.c.name, Prefix: s.c.id.Prefix(),
			Morphism: l.name, AsUpdate: s.update && !r.update,
		})
	}
}
