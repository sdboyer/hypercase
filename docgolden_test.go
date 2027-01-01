package hypercase_test

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/docmark"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// The doc golden checks that each marked block of a doc shows what its
// marker names, as package docmark reads markers and what each shows. What
// a block shows ends with a newline, has no carriage return and no line
// that would close the block, and each of its lines is indented as the
// block's opening fence is. The doc and its sources have no carriage
// return. A block with no marker is not checked.

const (
	docUpdateVar = "HYPERCASE_UPDATE_GOLDEN"
	docAdvice    = "If the change is intended, run HYPERCASE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing."
)

// TestDocs checks that each marked block of WALKTHROUGH.md and TUTORIAL.md
// shows what its marker names. With HYPERCASE_UPDATE_GOLDEN=1, it rewrites
// the blocks that differ.
func TestDocs(t *testing.T) {
	update, err := docUpdateMode(os.Getenv(docUpdateVar))
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"WALKTHROUGH.md", "TUTORIAL.md"} {
		blocks, problems := docGolden(".", name, update)
		for _, p := range problems {
			t.Error(p)
		}
		if blocks == 0 && len(problems) == 0 {
			t.Errorf("%s has no marked blocks, so nothing in it is checked", name)
		}
	}
}

// docUpdateMode reads the update variable's value: unset or empty checks the
// docs, 1 updates them, and anything else is refused, so that a value such
// as "true" can't pass for a check.
func docUpdateMode(v string) (bool, error) {
	switch v {
	case "":
		return false, nil
	case "1":
		return true, nil
	}
	return false, fmt.Errorf("%s is %q; set it to 1 to update the docs' blocks, or leave it unset", docUpdateVar, v)
}

type docProblem struct {
	msg     string
	differs bool // the block differs from its source, which an update fixes
}

// docGolden checks the marked blocks of the doc at root/name against their
// sources under root, and returns how many marked blocks it has and a message
// for each problem, in doc order. With update, it rewrites each block that
// differs instead of reporting it.
func docGolden(root, name string, update bool) (blocks int, problems []string) {
	path := filepath.Join(root, name)
	doc, err := os.ReadFile(path)
	if err != nil {
		return 0, []string{err.Error()}
	}
	out, blocks, found := docRegenerate(os.DirFS(root), name, doc)
	for _, p := range found {
		if !update || !p.differs {
			problems = append(problems, p.msg)
		}
	}
	// The doc is renamed into place, since another package's tests may
	// read it as the update runs.
	if update && !bytes.Equal(out, doc) {
		if err := archive.WriteFile(path, out); err != nil {
			problems = append(problems, err.Error())
		}
	}
	return blocks, problems
}

// docRegenerate returns doc with each marked block's contents regenerated
// from src, how many marked blocks it has, and its problems in doc order. A
// block it can't regenerate it leaves as it is. A doc with a carriage return
// is returned as it is, with a problem for each line that has one:
// CommonMark ends a line at one, so its fences can't be found by splitting at
// newlines.
func docRegenerate(src fs.FS, name string, doc []byte) (out []byte, blocks int, problems []docProblem) {
	lines := docmark.Lines(doc)
	for i, l := range lines {
		if bytes.IndexByte(l.Text, '\r') >= 0 {
			problems = append(problems, docProblem{msg: fmt.Sprintf("%s:%d: the line has a carriage return; %s", name, i+1, docmark.CRNote)})
		}
	}
	if problems != nil {
		return doc, 0, problems
	}
	texts := make([]string, len(lines)-1)
	for i, l := range lines[:len(lines)-1] {
		texts[i] = l.Trimmed()
	}
	done := 0 // the bytes of doc already copied to out
	for _, b := range docmark.Scan(texts) {
		fail := func(format string, args ...any) {
			problems = append(problems, docProblem{msg: fmt.Sprintf("%s:%d: ", name, b.Line+1) + fmt.Sprintf(format, args...)})
		}
		switch {
		case b.Err != nil:
			fail("%v", b.Err)
			continue
		case b.Marker == nil:
			continue
		}
		blocks++
		m := b.Marker
		var want []byte
		var err error
		switch m.Kind {
		case docmark.Source:
			want, err = docSource(src, m.Path, m.Region)
		case docmark.Tree:
			want, err = docTree(src, m.Path)
		case docmark.Sections:
			want, err = docSections(src, m.Path, m.Names)
		default:
			want, err = docMatrix(src, m.Path, m.Names)
		}
		if err == nil {
			want, err = docIndent(m.Text, want, b.Indent, b.Fence)
		}
		if err != nil {
			fail("%v", err)
			continue
		}
		start, stop := lines[b.Open+1].Off, lines[b.Close].Off
		if got := doc[start:stop]; !bytes.Equal(got, want) {
			k, gotLine, wantLine := docFirstDiff(got, want)
			problems = append(problems, docProblem{differs: true, msg: fmt.Sprintf(
				"%s:%d: the block differs from %s, first at line %d:\n\tdoc:    %s\n\tsource: %s\n%s",
				name, b.Line+1, m.Text, b.Open+2+k, gotLine, wantLine, docAdvice)})
			out = append(out, doc[done:start]...)
			out = append(out, want...)
			done = stop
		}
	}
	return append(out, doc[done:]...), blocks, problems
}

// docIndent returns body, what the marker naming what shows, as a block
// opened by fence, indented by indent, shows it: each line indented as the
// fence is.
func docIndent(what string, body []byte, indent, fence string) ([]byte, error) {
	switch {
	case bytes.IndexByte(body, '\r') >= 0:
		return nil, fmt.Errorf("%s has a carriage return; %s", what, docmark.CRNote)
	case len(body) > 0 && body[len(body)-1] != '\n':
		return nil, fmt.Errorf("%s doesn't end with a newline, and the block's closing fence starts a line", what)
	}
	lines := docmark.Lines(body)
	var out []byte
	for j, l := range lines[:len(lines)-1] {
		// Indentation is all spaces, so a line closes the indented block
		// exactly when it would close the block unindented.
		if docmark.Closes(l.Trimmed(), "", fence) {
			return nil, fmt.Errorf("%s: line %d of the block would close it; give the block a longer fence", what, j+1)
		}
		if len(l.Text) > 1 {
			out = append(out, indent...)
		}
		out = append(out, l.Text...)
	}
	return out, nil
}

// docRead returns the file at name in src.
func docRead(src fs.FS, name string) ([]byte, error) {
	data, err := fs.ReadFile(src, name)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, fmt.Errorf("%s doesn't exist", name)
	}
	if err != nil {
		return nil, fmt.Errorf("can't read %s: %v", name, err)
	}
	return data, nil
}

// docSource returns region of source, or the whole of it if region is "",
// as a source marker shows it.
func docSource(src fs.FS, source, region string) ([]byte, error) {
	data, err := docRead(src, source)
	if err != nil {
		return nil, err
	}
	lines, shown, err := docmark.Shown(source, data, region)
	if err != nil {
		return nil, err
	}
	var out []byte
	for _, j := range shown {
		out = append(out, lines[j].Text...)
	}
	return out, nil
}

// docTree returns the files under the directory dir in src, one to a line,
// each by its slash path from dir, in the order of the paths, as a tree
// marker shows them. dir is a directory with a file under it, and each
// entry under it is a directory or a regular file.
func docTree(src fs.FS, dir string) ([]byte, error) {
	var paths []string
	err := fs.WalkDir(src, dir, func(p string, d fs.DirEntry, err error) error {
		switch {
		case errors.Is(err, fs.ErrNotExist) && p == dir:
			return fmt.Errorf("%s doesn't exist", dir)
		case err != nil:
			return fmt.Errorf("can't read %s: %v", p, err)
		case p == dir && !d.IsDir():
			return fmt.Errorf("%s is not a directory", dir)
		case d.IsDir():
			return nil
		case !d.Type().IsRegular():
			return fmt.Errorf("%s is not a regular file", p)
		}
		paths = append(paths, strings.TrimPrefix(p, dir+"/"))
		return nil
	})
	if err != nil {
		return nil, err
	}
	if len(paths) == 0 {
		return nil, fmt.Errorf("%s has no file", dir)
	}
	slices.Sort(paths)
	return []byte(strings.Join(paths, "\n") + "\n"), nil
}

// docCorpusRoot returns the registries of the corpus root at dir in src,
// the repository's top, as a run of the root reads them.
func docCorpusRoot(src fs.FS, dir string) (*registry.Declared, error) {
	c, err := root.ParseRepoDir(dir)
	if err != nil {
		return nil, err
	}
	d, err := registry.ReadDeclared(src, c, false)
	if err != nil {
		return nil, fmt.Errorf("reading the registries of %s: %v", dir, err)
	}
	return d, nil
}

// docMerged returns the archive at p in src, of the corpus root d's
// registries, merged with the files of its hypercases in their harness
// directories, as a run reads it. p is <corpus root>/testdata/<corpus>/
// <name>.txtar, and the archive has only what people write, as
// archive.Check finds it.
func docMerged(src fs.FS, d *registry.Declared, p string) (*archive.Archive, error) {
	data, err := docRead(src, p)
	if err != nil {
		return nil, err
	}
	a := archive.Parse(data)
	if ps := a.Check(); len(ps) > 0 {
		msgs := make([]string, len(ps))
		for i, pr := range ps {
			msgs[i] = pr.String()
		}
		return nil, fmt.Errorf("%s has problems of form:\n\t%s", p, strings.Join(msgs, "\n\t"))
	}
	corpus, name := path.Base(path.Dir(p)), strings.TrimSuffix(path.Base(p), ".txtar")
	merged, _, err := subtree.ReadDeclared(src, d, corpus, name, a)
	if err != nil {
		return nil, fmt.Errorf("reading the files of %s in the harness directories: %v", p, err)
	}
	return merged, nil
}

// docArchiveRoot returns the corpus root of the archive at p, which is
// <corpus root>/testdata/<corpus>/<name>.txtar.
func docArchiveRoot(p string) (string, error) {
	testdata := path.Dir(path.Dir(p))
	if !strings.HasSuffix(p, ".txtar") || path.Base(testdata) != "testdata" {
		return "", fmt.Errorf("%s is no archive of a corpus, at <corpus root>/testdata/<corpus>/<name>.txtar", p)
	}
	return path.Dir(testdata), nil
}

// docSections returns the sections of the archive at p that names match, in
// the archive's order, as txtar writes them: of the archive merged with
// the files of its hypercases in the harness directories, as a run reads it.
func docSections(src fs.FS, p string, names []string) ([]byte, error) {
	dir, err := docArchiveRoot(p)
	if err != nil {
		return nil, err
	}
	d, err := docCorpusRoot(src, dir)
	if err != nil {
		return nil, err
	}
	a, err := docMerged(src, d, p)
	if err != nil {
		return nil, err
	}
	sections := a.Sections
	hits, err := docmark.MatchSections(p, sections, names)
	if err != nil {
		return nil, err
	}
	var b bytes.Buffer
	for _, k := range hits {
		fmt.Fprintf(&b, "-- %s --\n", sections[k].Name)
		b.Write(sections[k].Data)
	}
	return b.Bytes(), nil
}

// docMatrix returns the outcome of each hypercase of the corpus root at dir, for
// the tests named: one row per input, each base followed by its variants in
// the archive's order, and one entry per test. Each archive is read merged
// with the files of its hypercases in the harness directories, as a run reads
// it. An entry with no outcome is "-", and one a gap marks says so. A
// perturbation's variant that the perturbation declines, one with a
// declined file and no inputs beside it, is "declined" for each test; the
// reason is in the declined file. One with neither is one the update has
// yet to write. Each archive is one archive.Check accepts, its merged form
// is one archive.CheckWithWritten accepts, each perturbation's variant has
// inputs or a declined file, and each test named has an outcome in some
// row.
func docMatrix(src fs.FS, dir string, tests []string) ([]byte, error) {
	archives, err := fs.Glob(src, path.Join(dir, "testdata", "*", "*.txtar"))
	if err != nil {
		return nil, err
	}
	if len(archives) == 0 {
		return nil, fmt.Errorf("%s has no archive", dir)
	}
	slices.Sort(archives)
	d, err := docCorpusRoot(src, dir)
	if err != nil {
		return nil, err
	}
	rows := [][]string{append([]string{"input"}, tests...)}
	ran := make([]bool, len(tests))
	for _, p := range archives {
		a, err := docMerged(src, d, p)
		if err != nil {
			return nil, err
		}
		if ps := a.CheckWithWritten(); len(ps) > 0 {
			msgs := make([]string, len(ps))
			for i, pr := range ps {
				msgs[i] = pr.String()
			}
			return nil, fmt.Errorf("%s, merged with the files of its hypercases, has problems of form:\n\t%s", p, strings.Join(msgs, "\n\t"))
		}
		name := path.Base(path.Dir(p)) + "/" + strings.TrimSuffix(path.Base(p), ".txtar")
		inputs := []archive.VariantInput{{}} // the base, whose prefix is ""
		inputs = append(inputs, a.Variants()...)
		for _, v := range inputs {
			prefix, label := "", name
			if !v.ID.IsBase() {
				prefix, label = v.ID.Prefix(), name+"/"+v.ID.String()
			}
			row := []string{label}
			_, declined := a.Section(prefix + archive.Declined)
			if v.ID.Kind() == archive.Perturbation && !v.Inputs && !declined {
				return nil, fmt.Errorf("%s: %s has neither inputs nor a declined file, so the update has yet to write it", p, v.ID)
			}
			if v.ID.Kind() == archive.Perturbation && !v.Inputs {
				for range tests {
					row = append(row, archive.Declined)
				}
				rows = append(rows, row)
				continue
			}
			for i, test := range tests {
				data, ok := a.Section(v.ID.Out(archive.NewTestID(test, lang.Go), archive.OutcomeFile).String())
				if !ok {
					row = append(row, "-")
					continue
				}
				o, err := archive.ParseOutcome(data)
				if err != nil {
					return nil, fmt.Errorf("%s: %s's %s hypercase: %v", p, label, test, err)
				}
				ran[i] = true
				state := o.State
				if o.Detail != "" {
					state += " " + o.Detail
				}
				if docMarked(a, v, test) {
					state += " (known gap)"
				}
				row = append(row, state)
			}
			rows = append(rows, row)
		}
	}
	for i, test := range tests {
		if !ran[i] {
			return nil, fmt.Errorf("%s's corpus has no hypercase of a test named %s", dir, test)
		}
	}
	widths := make([]int, len(rows[0]))
	for _, r := range rows {
		for i, c := range r {
			widths[i] = max(widths[i], len(c))
		}
	}
	var b bytes.Buffer
	for _, r := range rows {
		var line string
		for i, c := range r {
			if i < len(r)-1 {
				c += strings.Repeat(" ", widths[i]-len(c)+2)
			}
			line += c
		}
		b.WriteString(strings.TrimRight(line, " ") + "\n")
	}
	return b.Bytes(), nil
}

// docMarked reports whether a gap marks the test's hypercase of the input
// v of the archive: a line of a hand-written variant's own gaps, or of the
// base's, which also marks its perturbations' variants.
func docMarked(a *archive.Archive, v archive.VariantInput, test string) bool {
	gaps, perturbation := a.Gaps(), archive.InputID{}
	switch v.ID.Kind() {
	case archive.Variant:
		gaps = v.Gaps
	case archive.Perturbation:
		perturbation = v.ID
	}
	for _, g := range gaps {
		if g.Perturbation == perturbation && g.Test == archive.NewTestID(test, lang.Go) {
			return true
		}
	}
	return false
}

// docFirstDiff returns the first line, counted from 0, at which got and want
// differ, and each one's line there, quoted, or a note that it has ended.
func docFirstDiff(got, want []byte) (int, string, string) {
	g, w := docmark.Lines(got), docmark.Lines(want)
	for k := 0; ; k++ {
		gl, wl := "(the block ends)", "(the source ends)"
		if k < len(g)-1 {
			gl = fmt.Sprintf("%q", g[k].Text)
		}
		if k < len(w)-1 {
			wl = fmt.Sprintf("%q", w[k].Text)
		}
		if gl != wl {
			return k, gl, wl
		}
	}
}
