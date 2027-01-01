package view

import (
	"cmp"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/registry"
)

// The kinds of a stage.
const (
	// StageInput is an archive's input: its base's input view, its in/
	// sections.
	StageInput = "input"
	// StageVariant is a variant's input view: the base's with the
	// variant's own in/ sections laid over it, less what it deletes.
	StageVariant = "variant"
	// StageMorphism is a morphism's hypercase: a file morphism's product,
	// under via/<morphism>/, which is the input view of the tests past
	// it, then what its hypercase wrote under out/<morphism>/, its
	// declared outputs, a value morphism's rendering of its product and
	// its error among them. One run writes both, so they are one stage.
	StageMorphism = "morphism"
	// StageTest is a suite's outputs, under out/<suite>/.
	StageTest = "test"
)

// A Stage is one place a hypercase's input passes through on its way to its
// test's outputs: the archive's input, the variant's, each morphism's on
// the test's path, and the test's outputs. A row's stages are those of its
// hypercases' paths, each once, in the order the first path that passes each
// reaches it: a morphism's stage is the same on every path through it.
type Stage struct {
	// ID names the stage among its row's: in for the input, the variant's
	// prefix less its slash (variant/<name> or perturbation/<name>/<lang>),
	// and out/<test>/<lang> for a morphism's or a suite's hypercase.
	ID   string `json:"id"`
	Kind string `json:"kind"`
	// Name is the variant's name, or the test's, or "" for the input.
	Name string `json:"name,omitempty"`
	// Test is the morphism or the suite whose hypercase the stage shows, or ""
	// for the input and the variant.
	Test string `json:"test,omitempty"`
	// Files are the stage's files, by path.
	Files []StageFile `json:"files"`
	// Gone are, under the changes view, the files the stage had at the
	// base and lacks at the head, each removed, by path: a page shows what
	// the stage lost beside what it has. AddSince fills them.
	Gone []FileDiff `json:"gone,omitempty"`
	// Error is the section of the test's error.txt, where its hypercase
	// wrote one, or "".
	Error string `json:"error,omitempty"`
	// Opaque records a value morphism's stage whose hypercase wrote no file of
	// its own: none but its error.txt, its stderr.txt or its failure. A
	// value morphism's product is a Go value no archive commits, so its
	// stage shows what its hypercase wrote with WriteFile, or, where it wrote
	// nothing, the morphism alone. A file morphism's product is its
	// stage's, so its stage is never opaque.
	Opaque bool `json:"opaque,omitempty"`
	// Layout is what a stage's files are laid out as: "input" for an
	// input view, the archive's or a variant's, which share the corpus's
	// layout; and otherwise "files:", then a line for each file of its
	// product's, where it has a product's, each as "via " and its path,
	// as the tests past the morphism read them, or else for each of its
	// files, by its path, so no other stage's is an input view's. Stages
	// with one Layout can be diffed file by file, each file of either: a
	// file morphism's hypercase's own files then differ as they may, as one
	// that only one stage has is added or removed.
	Layout string `json:"layout"`
	// Same are, for each stage before this one on some path of the row
	// with the same Layout, by the order of the paths, how this stage's
	// files differ from that one's, but where neither has files, which
	// leaves nothing to diff.
	Same []StageDiff `json:"same"`
}

// A StageFile is one file of a stage: its path in the stage, and the
// archive section that commits it. Product records a file of a file
// morphism's product, by its path under via/<morphism>/, which the
// tests past the morphism read; any other file of a morphism's stage is
// its hypercase's own, by its path under out/<morphism>/. A file is
// one stage's by its path and whether it is a product's, so a product's
// file and a hypercase's own file of one path are two.
type StageFile struct {
	Path    string `json:"path"`
	Section string `json:"section"`
	Product bool   `json:"product,omitempty"`
	// Description is the description of the output declaration of the
	// file's test that its path matches, a morphism's product declaration
	// for a file of its product, or nil where the file is an input view's,
	// or where no declaration, or more than one, matches it, as
	// registry.OneMatch decides.
	Description Text `json:"description,omitempty"`
	// From is, for each stage before this one on a path of the row, by its
	// ID, the files of it that this file comes from, as its inputs map
	// says, composed through the stages between: a file that comes from
	// lines of a file morphism's product comes from the lines of the input
	// that the product's file comes from. An inputs map is a file's, not a
	// line's, so through a stage, a file comes from the whole of the lines
	// its source there comes from. A stage none of whose files this one
	// comes from is absent.
	From map[string][]Source `json:"from"`
	// Since is, under the changes view, how the file differs from the
	// file of its path in the same stage at the base, or nil where the two
	// have the same bytes. AddSince fills it.
	Since *FileDiff `json:"since,omitempty"`
}

// A Source is a file of an earlier stage that a file comes from.
type Source struct {
	// File is the file's index among its stage's Files.
	File int `json:"file"`
	// Lines are its lines the file comes from, as runs [first, last] from
	// 1, in order, or none where it comes from the whole file.
	Lines [][2]int `json:"lines,omitempty"`
	// At is, for a file of a value morphism's stage, which no later file's
	// inputs map names, the stage at which the two meet: the morphism's
	// input view, some of whose lines both come from. The file is then a
	// source as a whole. It is "" for a source an inputs map names.
	At string `json:"at,omitempty"`
}

// A StageDiff is how a stage's files differ from an earlier stage's of
// the same layout: each path either has whose bytes differ, by path.
type StageDiff struct {
	Stage string     `json:"stage"`
	Files []FileDiff `json:"files"`
}

// A FileDiff is one file's diff between two stages, by its path and
// whether it is a product's, as a StageFile is: How is added, for a file
// only the later stage has, removed, for one only the earlier has, or
// changed. Diff is the later file's lines' diff from the earlier's, where
// both are text, and empty where either isn't, as no line diff shows such
// a file.
type FileDiff struct {
	Path    string   `json:"path"`
	Product bool     `json:"product,omitempty"`
	How     string   `json:"how"`
	Diff    LineDiff `json:"diff"`
}

// A LineDiff is how a file's lines differ from an earlier file's, as a
// page marks it on the later one: the runs of its lines the earlier
// lacks, and the runs of the earlier's it lacks, each with its text and
// where it sits in the later file.
type LineDiff struct {
	// Added are the later file's lines the earlier lacks, as runs
	// [first, last] from 1.
	Added [][2]int `json:"added"`
	// Removed are the earlier file's lines the later lacks, by run.
	Removed []Removed `json:"removed"`
}

// A Removed run is lines of an earlier file that a later one lacks.
type Removed struct {
	// At is the later file's line the run comes just before, from 1, or
	// one past its last line for a run at its end; From is the run's first
	// line in the earlier file.
	At   int `json:"at"`
	From int `json:"from"`
	// Lines are the run's lines, as a diff shows them: without their
	// newlines, quoted where they hold a control character.
	Lines []string `json:"lines"`
}

// NewLineDiff returns how b's lines differ from a's.
func NewLineDiff(a, b []byte) LineDiff {
	d := LineDiff{Added: [][2]int{}, Removed: []Removed{}}
	lines := diff.SplitLines(a)
	for _, r := range diff.Changed(a, b) {
		if r.Kind == '+' {
			d.Added = append(d.Added, [2]int{r.B, r.B + r.N - 1})
			continue
		}
		rm := Removed{At: r.B, From: r.A, Lines: make([]string, r.N)}
		for k := range r.N {
			rm.Lines[k] = diff.Display(lines[r.A-1+k])
		}
		d.Removed = append(d.Removed, rm)
	}
	return d
}

// Files a morphism's hypercase can hold though it wrote none itself: inputs is
// among a hypercase's files where the run doesn't run it, as one committed
// beside it is a file the run fails.
var framework = map[string]bool{"error.txt": true, "stderr.txt": true, "failure": true, "inputs": true}

// AddStages gives each row its stages, and each of its hypercases its paths
// and its address, from the rows, the tests and the archives' sections.
func (m *Model) AddStages() {
	decls := map[string]Test{}
	for _, c := range m.Tests {
		decls[c.Name] = c
	}
	secs, all := sectionsOf(m), allSections(m)
	for ci := range m.Corpora {
		c := &m.Corpora[ci]
		for ri := range c.Rows {
			r := &c.Rows[ri]
			in := r.ID
			b := &stager{row: r, in: in.Input(), corpus: c.Name, decls: decls, secs: secs[r.Archive], all: all[r.Archive], at: map[string]int{}}
			// A row's input view is its stages' first, whether or not a
			// hypercase's path passes it, as a row with no hypercases has none.
			b.input()
			if !b.in.IsBase() {
				b.variant()
			}
			for k := range r.Hypercases {
				hc := &r.Hypercases[k]
				hc.Address = archive.NewHypercaseID(in.Corpus(), in.Archive(), in.Input(), hc.TestID).String()
				hc.Paths = [][]string{}
				for _, morphisms := range pathsOf(decls[hc.Test], c.Name) {
					p := b.path(morphisms, hc.Test)
					hc.Paths = append(hc.Paths, p)
					b.compose(p)
				}
			}
			r.Stages = b.stages
			if r.Stages == nil {
				r.Stages = []Stage{}
			}
		}
	}
}

// AddSince gives each stage of each row, under the changes view, how
// each of its files differs from the file of its path in the same stage
// of the input's row at base, the base's model, and the files that stage
// has and this one lacks: a stage's files are compared as the stage shows
// them, an input view's as its variant lays them out. Where the base has
// no such row, or the row no such stage, every file of the stage is one
// the base lacks.
func (m *Model) AddSince(base *Model) {
	rows := rowsByInput(base)
	bsecs, hsecs := allSections(base), allSections(m)
	for ci := range m.Corpora {
		for ri := range m.Corpora[ci].Rows {
			r := &m.Corpora[ci].Rows[ri]
			br, inBase := rows[r.Input]
			for si := range r.Stages {
				s := &r.Stages[si]
				was := map[fileKey]Section{}
				var before []StageFile
				if i := slices.IndexFunc(br.Stages, func(x Stage) bool { return x.ID == s.ID }); inBase && i >= 0 {
					before = br.Stages[i].Files
					for _, f := range before {
						was[keyOf(f)] = bsecs[br.Archive][f.Section]
					}
				}
				now := map[fileKey]bool{}
				for fi := range s.Files {
					f := &s.Files[fi]
					now[keyOf(*f)] = true
					a, inA := was[keyOf(*f)]
					c := hsecs[r.Archive][f.Section]
					if fd, ok := diffFile(keyOf(*f), a, inA, c, true); ok {
						f.Since = &fd
					}
				}
				for _, f := range before {
					if !now[keyOf(f)] {
						fd, _ := diffFile(keyOf(f), was[keyOf(f)], true, Section{}, false)
						s.Gone = append(s.Gone, fd)
					}
				}
			}
		}
	}
}

// A fileKey is what makes a file one stage's: its path, and whether it is
// a file morphism's product's.
type fileKey struct {
	path    string
	product bool
}

func keyOf(f StageFile) fileKey { return fileKey{f.Path, f.Product} }

// compare orders keys by path, then a hypercase's own file before a product's.
func (k fileKey) compare(o fileKey) int {
	if c := strings.Compare(k.path, o.path); c != 0 {
		return c
	}
	switch {
	case k.product == o.product:
		return 0
	case o.product:
		return -1
	}
	return 1
}

// diffFile returns how a file differs between two stages, from a, the
// earlier's section, to c, the later's, where inA and inC say each stage
// has the file; and false where both have it with the same bytes.
func diffFile(k fileKey, a Section, inA bool, c Section, inC bool) (FileDiff, bool) {
	fd := FileDiff{Path: k.path, Product: k.product, How: "changed", Diff: LineDiff{Added: [][2]int{}, Removed: []Removed{}}}
	switch {
	case !inA:
		fd.How = "added"
	case !inC:
		fd.How = "removed"
	case a.Base64 == c.Base64 && a.Data == c.Data:
		return fd, false
	}
	if inA && a.Base64 || inC && c.Base64 {
		return fd, true
	}
	fd.Diff = NewLineDiff([]byte(a.Data), []byte(c.Data))
	return fd, true
}

// pathsOf returns the morphisms of a test's paths from a corpus, nearest
// the test first: one with no morphisms where the test records none from
// it, as a test no registry lists doesn't.
func pathsOf(decl Test, corpus string) [][]string {
	var out [][]string
	for _, p := range decl.Paths {
		if p.Corpus == corpus {
			out = append(out, p.Morphisms)
		}
	}
	if len(out) == 0 {
		out = [][]string{nil}
	}
	return out
}

// A stager builds one row's stages.
type stager struct {
	row    *Row
	in     archive.InputID // the row's input
	corpus string
	decls  map[string]Test
	secs   map[string]Section
	all    map[string]Section // secs, with the sections the loader dropped
	stages []Stage
	at     map[string]int // a stage's index in stages, by ID
}

// path returns the stages of a path of morphisms to a test, by ID, making
// each the row doesn't have yet.
func (b *stager) path(morphisms []string, test string) []string {
	ids := []string{b.input()}
	if !b.in.IsBase() {
		ids = append(ids, b.variant())
	}
	for i := len(morphisms) - 1; i >= 0; i-- {
		ids = append(ids, b.own(morphisms[i]))
	}
	return append(ids, b.own(test))
}

// add returns a stage's ID, adding it first where the row lacks it.
func (b *stager) add(id string, newStage func() Stage) string {
	if _, ok := b.at[id]; !ok {
		s := newStage()
		s.ID, s.Same = id, []StageDiff{}
		if s.Files == nil {
			s.Files = []StageFile{}
		}
		if s.Layout == "" {
			s.Layout = "files:"
			product := slices.ContainsFunc(s.Files, func(f StageFile) bool { return f.Product })
			for _, f := range s.Files {
				switch {
				case f.Product:
					s.Layout += "\nvia " + f.Path
				case !product:
					s.Layout += "\n" + f.Path
				}
			}
		}
		b.at[id] = len(b.stages)
		b.stages = append(b.stages, s)
	}
	return id
}

func (b *stager) stage(id string) *Stage { return &b.stages[b.at[id]] }

func (b *stager) input() string {
	return b.add(inputStage, func() Stage {
		return Stage{Kind: StageInput, Layout: "input", Files: viewFiles(newVariant(&Row{}, b.secs).Files)}
	})
}

func (b *stager) variant() string {
	return b.add(b.in.String(), func() Stage {
		return Stage{Kind: StageVariant, Name: b.row.Name, Layout: "input", Files: viewFiles(newVariant(b.row, b.secs).Files)}
	})
}

// The IDs of an input's stage and a test's hypercase's: in and
// out/<test>/<lang>. A variant's stage's is its input's name in the
// archive.
const inputStage = archive.In

func ownStage(test archive.TestID) string {
	return strings.TrimSuffix(archive.InputID{}.OutDir(test), "/")
}

// own is a test's hypercase's stage: a morphism's or a suite's, a file
// morphism's product's files first.
func (b *stager) own(test string) string {
	id := b.decls[test].ID
	return b.add(ownStage(id), func() Stage {
		s := Stage{Kind: StageTest, Name: test, Test: test}
		if b.decls[test].Kind == Morphism {
			s.Kind, s.Opaque = StageMorphism, !b.decls[test].File
		}
		hc, _ := hypercaseAt(*b.row, test)
		if b.decls[test].File {
			for _, p := range hc.Product {
				s.Files = append(s.Files, StageFile{Path: p, Section: b.in.Via(id, p).String(), Product: true, Description: describe(b.decls[test].ProductFiles, p)})
			}
		}
		for _, p := range hc.Files {
			s.Files = append(s.Files, StageFile{Path: p, Section: b.in.Out(id, p).String(), Description: describe(b.decls[test].Outputs, p)})
			if !framework[p] {
				s.Opaque = false
			}
		}
		if slices.Contains(hc.Files, "error.txt") {
			s.Error = b.in.Out(id, "error.txt").String()
		}
		return s
	})
}

// describe is the description of the one declaration among outs whose
// pattern matches a file's path, or nil where none does or more than one
// does.
func describe(outs []Output, p string) Text {
	patterns := make([]string, len(outs))
	for i, o := range outs {
		patterns[i] = o.Pattern
	}
	if i := registry.OneMatch(patterns, p); i >= 0 {
		return outs[i].Description
	}
	return nil
}

// viewFiles are an input view's files as a stage's.
func viewFiles(in []InputFile) []StageFile {
	out := make([]StageFile, len(in))
	for i, f := range in {
		out[i] = StageFile{Path: f.Path, Section: f.Section}
	}
	return out
}

// onDisk reports whether a stage has an input view a test reads: an
// input's, a variant's or a file morphism's, its product.
func (b *stager) onDisk(s *Stage) bool {
	return s.Kind == StageInput || s.Kind == StageVariant || s.Kind == StageMorphism && b.decls[s.Test].File
}

// view returns the indexes of a stage's files of the input view a test
// past it reads: each of an input's or a variant's, and a file
// morphism's product's.
func view(s *Stage) []int {
	var out []int
	for i, f := range s.Files {
		if s.Kind != StageMorphism || f.Product {
			out = append(out, i)
		}
	}
	return out
}

// inputOf returns the index on a path of the stage whose input view the
// test of the stage at k reads, or -1 for the input, which reads none: the
// nearest stage on disk before it.
func (b *stager) inputOf(p []string, k int) int {
	for i := k - 1; i >= 0; i-- {
		if b.onDisk(b.stage(p[i])) {
			return i
		}
	}
	return -1
}

// compose fills the From of each file of each stage on a path, to each
// stage before it there.
func (b *stager) compose(p []string) {
	for k := range p {
		s := b.stage(p[k])
		in := b.inputOf(p, k)
		for fi := range s.Files {
			f := &s.Files[fi]
			if f.From == nil {
				f.From = map[string][]Source{}
			}
			ranges, all := b.mapOf(s, f)
			for e := range k {
				src := b.sources(p, e, k, in, ranges, all)
				// A file pairs with a morphism's own files by meeting
				// them, where it comes from none of them, whichever of
				// the morphism's product's files it comes from.
				E := b.stage(p[e])
				if E.Kind == StageMorphism && !slices.ContainsFunc(src, func(s Source) bool { return !E.Files[s.File].Product }) {
					src = append(src, b.meet(p, e, f)...)
				}
				if len(src) > 0 {
					f.From[p[e]] = merge(append(f.From[p[e]], src...))
				}
			}
		}
		b.same(p, k)
	}
}

// mapOf returns the ranges a stage's file comes from, as its hypercase's
// inputs map gives them, and whether it comes from all of its hypercase's
// input view. A variant's file comes from the archive's input's file of
// its path, as a whole.
func (b *stager) mapOf(s *Stage, f *StageFile) ([]Range, bool) {
	switch s.Kind {
	case StageInput:
		return nil, false
	case StageVariant:
		in := b.stage(inputStage)
		for _, g := range in.Files {
			if g.Path == f.Path {
				return []Range{{Section: g.Section}}, false
			}
		}
		return nil, false
	}
	hc, _ := hypercaseAt(*b.row, s.Test)
	key := f.Path
	if f.Product {
		// An inputs file maps a product's files under via/<morphism>/.
		key = archive.Via + "/" + b.decls[s.Test].ID.Name() + "/" + f.Path
	}
	for _, m := range hc.Inputs {
		if m.Path == key {
			return m.Ranges, m.All
		}
	}
	return nil, false
}

// sources returns the files of the stage at e on a path that a file of
// the stage at k comes from, by ranges or, with all, from all of the
// input view at in.
func (b *stager) sources(p []string, e, k, in int, ranges []Range, all bool) []Source {
	E := b.stage(p[e])
	var out []Source
	for _, r := range ranges {
		if r.Bad != "" {
			continue
		}
		if i := fileIndex(E, r.Section); i >= 0 {
			out = append(out, Source{File: i, Lines: lines(r)})
			continue
		}
		for x := k - 1; x > e; x-- {
			X := b.stage(p[x])
			if i := fileIndex(X, r.Section); i >= 0 {
				out = append(out, X.Files[i].From[p[e]]...)
				break
			}
		}
	}
	if all && in >= 0 {
		switch {
		case in == e:
			for _, i := range view(E) {
				out = append(out, Source{File: i})
			}
		case in > e:
			I := b.stage(p[in])
			for _, i := range view(I) {
				out = append(out, I.Files[i].From[p[e]]...)
			}
		}
	}
	return out
}

// meet returns the files of the morphism's stage at e on a path that a
// later file meets, but its product's: whose sources at the morphism's
// input view overlap the later file's there. No inputs map names a
// morphism's own files, so this is how a later file pairs with them.
func (b *stager) meet(p []string, e int, f *StageFile) []Source {
	in := b.inputOf(p, e)
	if in < 0 {
		return nil
	}
	at := p[in]
	var out []Source
	for i, v := range b.stage(p[e]).Files {
		if !v.Product && overlap(v.From[at], f.From[at]) {
			out = append(out, Source{File: i, At: at})
		}
	}
	return out
}

// overlap reports whether two files' sources at one stage share a line.
func overlap(a, b []Source) bool {
	for _, x := range a {
		for _, y := range b {
			if x.File != y.File {
				continue
			}
			if len(x.Lines) == 0 || len(y.Lines) == 0 {
				return true
			}
			for _, u := range x.Lines {
				for _, v := range y.Lines {
					if u[0] <= v[1] && v[0] <= u[1] {
						return true
					}
				}
			}
		}
	}
	return false
}

// fileIndex returns the index of a stage's file that a section commits, or
// -1.
func fileIndex(s *Stage, section string) int {
	for i, f := range s.Files {
		if f.Section == section {
			return i
		}
	}
	return -1
}

// lines are a range's lines, or none for a whole section.
func lines(r Range) [][2]int {
	if r.Start == 0 && r.End == 0 {
		return nil
	}
	return [][2]int{{r.Start, r.End}}
}

// merge returns sources with one for each file and meeting stage, by file,
// each with its runs of lines in order and joined where they touch, or
// none where some source is the whole file.
func merge(src []Source) []Source {
	slices.SortStableFunc(src, func(a, b Source) int { return cmp.Or(cmp.Compare(a.File, b.File), cmp.Compare(a.At, b.At)) })
	var out []Source
	for _, s := range src {
		n := len(out)
		if n == 0 || out[n-1].File != s.File || out[n-1].At != s.At {
			out = append(out, Source{File: s.File, Lines: slices.Clone(s.Lines), At: s.At})
			continue
		}
		last := &out[n-1]
		if len(last.Lines) == 0 {
			continue // already the whole file
		}
		if len(s.Lines) == 0 {
			last.Lines = nil
			continue
		}
		last.Lines = append(last.Lines, s.Lines...)
	}
	for i := range out {
		out[i].Lines = joinRuns(out[i].Lines)
	}
	return out
}

// joinRuns sorts runs of lines and joins those that overlap or touch.
func joinRuns(runs [][2]int) [][2]int {
	if len(runs) == 0 {
		return nil
	}
	slices.SortFunc(runs, func(a, b [2]int) int { return cmp.Or(cmp.Compare(a[0], b[0]), cmp.Compare(a[1], b[1])) })
	out := [][2]int{runs[0]}
	for _, r := range runs[1:] {
		last := &out[len(out)-1]
		if r[0] <= last[1]+1 {
			last[1] = max(last[1], r[1])
			continue
		}
		out = append(out, r)
	}
	return out
}

// same records, on the stage at k of a path, how its files differ from
// each earlier stage's on the path of its layout, but where neither has
// files.
func (b *stager) same(p []string, k int) {
	s := b.stage(p[k])
	for e := range k {
		E := b.stage(p[e])
		if E.Layout != s.Layout || len(E.Files)+len(s.Files) == 0 || slices.ContainsFunc(s.Same, func(d StageDiff) bool { return d.Stage == E.ID }) {
			continue
		}
		d := StageDiff{Stage: E.ID, Files: []FileDiff{}}
		was := map[fileKey]string{}
		for _, f := range E.Files {
			was[keyOf(f)] = f.Section
		}
		now := map[fileKey]string{}
		for _, f := range s.Files {
			now[keyOf(f)] = f.Section
		}
		keys := map[fileKey]bool{}
		for k := range was {
			keys[k] = true
		}
		for k := range now {
			keys[k] = true
		}
		for _, k := range slices.SortedFunc(maps.Keys(keys), fileKey.compare) {
			a, inA := was[k]
			c, inC := now[k]
			if fd, ok := diffFile(k, b.all[a], inA, b.all[c], inC); ok {
				d.Files = append(d.Files, fd)
			}
		}
		s.Same = append(s.Same, d)
	}
}

// Navigate gives each hypercase a page opens its neighbours: the nearest hypercases a
// page opens above it, below it, before it and after it, in the matrix with
// every axis open, a row for each row of each input's variants, as rowKey
// groups them, and a place across for each test, as a page lays them out: a
// test's hypercase in the row of a perturbation's variants is its language's
// variant's. Given Changes, that is the inputs, the rows with a variant that
// changed and the tests that changed first, as Changes orders them, then the
// rest, a row placed by its first variant that changed, one only the base has
// included; otherwise the matrix's order. A page opens a member's hypercase where
// Member.Opens says it does, or, given Changes, where its change is recorded
// and the head has its hypercase. Given Changes, the neighbours are only hypercases that
// changed, the page's first purpose then: a hypercase that didn't change has them
// too, but is none of them, and where no hypercase changed, no hypercase has any. A
// variant or a test only the base has is in no row and no place across.
func (m *Model) Navigate() {
	if m.Matrix == nil {
		return
	}
	// A row is an input's row of variants, by their indexes.
	type row struct {
		in *Input
		vs []int
	}
	inputs := map[string]*Input{}
	for gi := range m.Matrix.Rows {
		for ii := range m.Matrix.Rows[gi].Inputs {
			in := &m.Matrix.Rows[gi].Inputs[ii]
			inputs[in.Archive] = in
		}
	}
	testAt := map[string]int{}
	for i, t := range m.Matrix.Tests {
		testAt[t] = i
	}
	var rows []row
	var tests []string
	changed := map[[3]string]bool{}
	if ch := m.Changes; ch != nil {
		for _, h := range ch.Cases {
			for _, mc := range h.Members {
				changed[[3]string{h.Archive, h.Test, mc.Input}] = true
			}
		}
		// A variant only the base has places its row as the head's do.
		gone := map[[2]string]string{}
		for _, v := range ch.Gone {
			gone[[2]string{v.Archive, v.Input}] = rowKey(v.Kind, v.Name)
		}
		for _, ro := range ch.Rows {
			for _, io := range ro.Inputs {
				in := inputs[io.Archive]
				if in == nil {
					continue
				}
				vrs := variantRows(in)
				rowAt := map[string]int{}
				for r, vs := range vrs {
					v := in.Variants[vs[0]]
					rowAt[rowKey(v.Kind, v.Name)] = r
				}
				first := map[int]bool{}
				for _, c := range io.Variants {
					k, ok := gone[[2]string{io.Archive, c}]
					if v := variantOf(in, c); v >= 0 {
						k, ok = rowKey(in.Variants[v].Kind, in.Variants[v].Name), true
					}
					if r, has := rowAt[k]; ok && has && !first[r] {
						rows = append(rows, row{in, vrs[r]})
						first[r] = true
					}
				}
				for r, vs := range vrs {
					if !first[r] {
						rows = append(rows, row{in, vs})
					}
				}
			}
		}
		for _, tg := range ch.TestGroups {
			for _, to := range tg.Tests {
				for _, l := range to.Langs {
					if _, ok := testAt[l.Test]; ok && !l.Gone {
						tests = append(tests, l.Test)
					}
				}
			}
		}
	} else {
		for gi := range m.Matrix.Rows {
			for ii := range m.Matrix.Rows[gi].Inputs {
				in := &m.Matrix.Rows[gi].Inputs[ii]
				for _, vs := range variantRows(in) {
					rows = append(rows, row{in, vs})
				}
			}
		}
		tests = m.Matrix.Tests
	}
	hypercases := map[[2]string]*Hypercase{}
	for ci := range m.Corpora {
		for ri := range m.Corpora[ci].Rows {
			r := &m.Corpora[ci].Rows[ri]
			for k := range r.Hypercases {
				hypercases[[2]string{r.Input, r.Hypercases[k].Test}] = &r.Hypercases[k]
			}
		}
	}
	// at is the hypercase a page opens at a row and a test, or nil, and
	// whether its change is recorded: the hypercase of the row's one variant
	// that has a hypercase of the test, as only its language's perturbation's
	// variant does in a row of a perturbation's variants.
	at := func(i, j int) (*Hypercase, bool) {
		r, t := rows[i], tests[j]
		for _, v := range r.vs {
			c := r.in.Variants[v].Input
			hc := hypercases[[2]string{c, t}]
			if hc == nil {
				continue
			}
			ch := changed[[3]string{r.in.Archive, t, c}]
			if r.in.Cases[testAt[t]].Members[v].Opens || ch {
				return hc, ch
			}
			return nil, false
		}
		return nil, false
	}
	// opened are the hypercases a page opens, by row and test, and reached the
	// addresses of those a neighbour reaches, or "": given Changes, only
	// the hypercases that changed.
	opened := make([][]*Hypercase, len(rows))
	reached := make([][]string, len(rows))
	for i := range rows {
		opened[i], reached[i] = make([]*Hypercase, len(tests)), make([]string, len(tests))
		for j := range tests {
			c, ch := at(i, j)
			opened[i][j] = c
			if c != nil && (m.Changes == nil || ch) {
				reached[i][j] = c.Address
			}
		}
	}
	for i := range rows {
		for j := range tests {
			if c := opened[i][j]; c != nil {
				c.Neighbours = []string{"", "", "", ""}
			}
		}
	}
	// One pass each way along each test and each row: each hypercase's
	// neighbour that way is the last hypercase reached before it.
	for j := range tests {
		last := ""
		for i := range rows {
			if c := opened[i][j]; c != nil {
				c.Neighbours[0] = last
			}
			last = cmp.Or(reached[i][j], last)
		}
		last = ""
		for i := len(rows) - 1; i >= 0; i-- {
			if c := opened[i][j]; c != nil {
				c.Neighbours[1] = last
			}
			last = cmp.Or(reached[i][j], last)
		}
	}
	for i := range rows {
		last := ""
		for j := range tests {
			if c := opened[i][j]; c != nil {
				c.Neighbours[2] = last
			}
			last = cmp.Or(reached[i][j], last)
		}
		last = ""
		for j := len(tests) - 1; j >= 0; j-- {
			if c := opened[i][j]; c != nil {
				c.Neighbours[3] = last
			}
			last = cmp.Or(reached[i][j], last)
		}
	}
}
