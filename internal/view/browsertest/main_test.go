// Package browsertest tests the script of hypercase view's page in a
// headless Chrome: what the page does when a reader clicks, drags, points
// and presses keys. It is a module of its own, so that hypercase's module
// never requires the browser's driver, and it requires hypercase by a
// replace of its own, which no module that requires hypercase sees.
package browsertest

import (
	"bytes"
	"context"
	"errors"
	"flag"
	"fmt"
	"io/fs"
	"maps"
	"net/http"
	"net/http/httptest"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/chromedp/chromedp"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/report"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/view"
	"github.com/sdboyer/hypercase/internal/view/page"
)

// browser is the context of the Chrome every test opens its tabs in.
var browser context.Context

// TestMain starts one headless Chrome for every test, and fails the run
// where it can't: a machine with no Chrome fails these tests, and never
// skips them.
//
// No wait here has a limit of its own, so a slow machine makes the tests
// slow, and fails them only at the run's -timeout. That is the one limit.
// It bounds the browser's context, which Chrome's start, every tab and
// every wait inherit, so a correct run that isn't many times slower than
// usual never reaches it. The test binary's own alarm starts with the
// tests, after Chrome has started, so the browser's context ends a tenth
// of the -timeout before the alarm can go off: a test that hangs fails with
// where it waited, not with the panic of the whole binary. The cost is a
// wait that never comes true, as a broken page can leave one: it fails
// only at the browser's deadline, nine minutes into go test's default
// -timeout of ten. With -timeout 0, nothing ends it.
func TestMain(m *testing.M) {
	flag.Parse()
	page.NoMatchTimeouts()
	base, cancelRun := context.Background(), context.CancelFunc(func() {})
	if limit := runLimit(); limit > 0 {
		base, cancelRun = context.WithTimeout(base, limit-limit/10)
	}
	ctx, stop, err := startChrome(base, new(startOutput))
	if err != nil {
		fmt.Fprintf(os.Stderr, "browsertest: starting Chrome: %v\nThese tests drive the view's page in Chrome or Chromium, installed where chromedp looks for it.\n", err)
		cancelRun()
		os.Exit(1)
	}
	browser = ctx
	code := m.Run()
	stop()
	cancelRun()
	os.Exit(code)
}

// runLimit is the run's -timeout, 0 for none.
func runLimit() time.Duration {
	return flag.Lookup("test.timeout").Value.(flag.Getter).Get().(time.Duration)
}

// startChrome starts a headless Chrome in base, with opts after its own,
// and returns its context, and a func that stops it. Its sandbox is off, as
// a CI runner's kernel can refuse it, and every page it opens is one a
// test wrote. What Chrome prints until it has started goes to out. A
// Chrome that never answers fails when base ends, and then the error says
// what out has, which chromedp's leaves out.
func startChrome(base context.Context, out *startOutput, opts ...chromedp.ExecAllocatorOption) (context.Context, func(), error) {
	all := append(chromedp.DefaultExecAllocatorOptions[:], chromedp.NoSandbox, chromedp.StartTimeout(0), chromedp.CombinedOutput(out))
	actx, cancelAlloc := chromedp.NewExecAllocator(base, append(all, opts...)...)
	ctx, cancel := chromedp.NewContext(actx)
	if err := chromedp.Do(ctx); err != nil {
		cancel()
		cancelAlloc() // which waits until Chrome's output has all been read
		if base.Err() != nil {
			err = fmt.Errorf("%w, and Chrome printed:\n%s", err, out.String())
		}
		return nil, nil, err
	}
	out.stop()
	return ctx, func() { cancel(); cancelAlloc() }, nil
}

// startOutput is what Chrome prints until it has started, up to 64KB.
type startOutput struct {
	mu      sync.Mutex
	buf     bytes.Buffer
	stopped bool
}

func (o *startOutput) Write(p []byte) (int, error) {
	o.mu.Lock()
	defer o.mu.Unlock()
	if !o.stopped {
		o.buf.Write(p[:min(len(p), 64<<10-o.buf.Len())])
	}
	return len(p), nil
}

// stop drops what Chrome printed, and keeps nothing it prints after.
func (o *startOutput) stop() {
	o.mu.Lock()
	defer o.mu.Unlock()
	o.stopped = true
	o.buf = bytes.Buffer{}
}

func (o *startOutput) String() string {
	o.mu.Lock()
	defer o.mu.Unlock()
	return o.buf.String()
}

// TestDeadline: with a -timeout, the browser's context ends a tenth of it
// or more before the test binary's alarm, and a tab's context ends with
// the browser's; with -timeout 0, neither ends, and no alarm is set.
func TestDeadline(t *testing.T) {
	t.Parallel()
	limit := runLimit()
	alarm, alarms := t.Deadline()
	end, ends := browser.Deadline()
	if alarms != (limit > 0) || ends != (limit > 0) {
		t.Fatalf("with the -timeout %v, the alarm is set %t, and the browser's context ends %t; want both %t", limit, alarms, ends, limit > 0)
	}
	if ends && alarm.Sub(end) < limit/10 {
		t.Errorf("the browser's context ends %v before the alarm, want a tenth of the -timeout %v or more", alarm.Sub(end), limit)
	}
	if tabEnd, tabEnds := tab(t).Deadline(); tabEnds != ends || !tabEnd.Equal(end) {
		t.Errorf("a tab's context ends at %v (%t), want the browser's end, %v (%t)", tabEnd, tabEnds, end, ends)
	}
}

// TestStartOutput: a Chrome that never answers fails startChrome when its
// context ends, and the error says what it printed until then. A shell
// script stands in for Chrome: it prints a line, and waits.
func TestStartOutput(t *testing.T) {
	t.Parallel()
	fake := filepath.Join(t.TempDir(), "chrome")
	const line = "a stand-in for Chrome, which never answers"
	script := "#!/bin/sh\necho '" + line + "' >&2\nexec sleep 3600\n"
	if err := os.WriteFile(fake, []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
	base, cancel := context.WithCancel(context.Background())
	defer cancel()
	out := new(startOutput)
	done := make(chan error, 1)
	go func() {
		_, _, err := startChrome(base, out, chromedp.ExecPath(fake))
		done <- err
	}()
	// Once out has the stand-in's line, end the context, as the run's
	// deadline would. chromedp starts to read what Chrome prints only after
	// it has started Chrome, and doesn't if the context has ended by then,
	// so the context can't end sooner. The ticker only spaces the looks at
	// out.
	tick := time.NewTicker(10 * time.Millisecond)
	defer tick.Stop()
	for !strings.Contains(out.String(), line) {
		select {
		case err := <-done:
			t.Fatalf("startChrome ended before out had the stand-in's line: %v", err)
		case <-tick.C:
		}
	}
	cancel()
	if err := <-done; !errors.Is(err, context.Canceled) || !strings.Contains(err.Error(), "Chrome printed:\n"+line+"\n") {
		t.Errorf("startChrome of a Chrome that never answers gave %v; want the context's error, and what the stand-in printed", err)
	}
}

// toyDir is the sheets toy's module, in this repository's working tree.
const toyDir = "../../../walkthrough/sheets"

// hcTop is the top of this repository's working tree, whose
// testdata/hypercase/ has the toy's registries, and toyAt is the toy's
// module, by its slash path from there.
const hcTop, toyAt = "../../..", "walkthrough/sheets"

// toy makes a scratch repository of what hypercase view reads of the
// sheets toy's step 11, as cmd/hypercase's tests make it: its go.mod, each
// archive and _test.go file under step11/, and the harness directory of
// each package there, as they are in this repository's working tree,
// uncommitted, with the toy's module root the scratch repository's top.
func toy(t *testing.T) *gittest.Repo {
	t.Helper()
	files := map[string]string{}
	add := func(p string) {
		data, err := os.ReadFile(filepath.Join(toyDir, filepath.FromSlash(p)))
		if err != nil {
			t.Fatal(err)
		}
		files[p] = string(data)
	}
	add("go.mod")
	err := fs.WalkDir(os.DirFS(toyDir), "step11", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		dir := path.Dir(p)
		switch {
		case strings.HasSuffix(p, ".txtar") && path.Base(path.Dir(dir)) == "testdata",
			strings.HasSuffix(p, "_test.go"):
			add(p)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	maps.Copy(files, toyRegistries(t, "step11"))
	g := gittest.New(t)
	g.Write(files)
	return g
}

// toyRegistries returns the files of the Go harness directories, in this
// repository's working tree, of the toy's packages in dir or below it, a
// slash path from the toy's module root, each as it is in a repository
// whose top is the toy's module root: in the harness directory that names
// its package from there, a registry recording its corpus root's path
// from there.
func toyRegistries(t *testing.T, dir string) map[string]string {
	t.Helper()
	return registriesOf(t, lang.Go, toyAt, dir, func(pkg string) string { return pkg })
}

// registriesOf returns the files of the harness directories of the
// language l, in this repository's working tree, of the packages in dir or
// below it, a slash path from the module root at, a slash path from this
// repository's top, each as it is in a repository whose top is that module
// root: in the harness directory that names its package from there, as
// place gives it from the package's path from there, a registry recording
// its corpus root's path from there.
func registriesOf(t *testing.T, l, at, dir string, place func(pkg string) string) map[string]string {
	t.Helper()
	// fromToy returns p, a slash path from this repository's top, from the
	// module root, if it is there or below it.
	fromToy := func(p string) (string, bool) {
		if p == at {
			return ".", true
		}
		return strings.CutPrefix(p, at+"/")
	}
	regs := filepath.Join(hcTop, filepath.FromSlash(introot.Registries), l)
	entries, err := os.ReadDir(regs)
	if err != nil {
		t.Fatal(err)
	}
	files := map[string]string{}
	for _, e := range entries {
		pkg, ok := introot.PackageOfHarnessDir(e.Name())
		if !ok {
			continue
		}
		rel, ok := fromToy(pkg.Dir())
		if !ok || rel != dir && !strings.HasPrefix(rel, dir+"/") {
			continue
		}
		placed, err := introot.ParsePackage(place(rel))
		if err != nil {
			t.Fatal(err)
		}
		from, to := filepath.Join(regs, e.Name()), registry.DirOf(l, placed)
		err = fs.WalkDir(os.DirFS(from), ".", func(p string, d fs.DirEntry, err error) error {
			if err != nil || d.IsDir() {
				return err
			}
			data, err := os.ReadFile(filepath.Join(from, filepath.FromSlash(p)))
			if err != nil {
				return err
			}
			if p != introot.RegistryFile {
				files[to+"/"+p] = string(data)
				return nil
			}
			g, err := registry.Parse(data)
			if err != nil {
				return fmt.Errorf("the registry of %s: %v", e.Name(), err)
			}
			c, ok := fromToy(g.CorpusRoot.Dir())
			if !ok {
				return fmt.Errorf("the registry of %s names the corpus root %s, outside the toy", e.Name(), g.CorpusRoot)
			}
			if g.CorpusRoot, err = introot.ParseRepoDir(c); err != nil {
				return err
			}
			files[to+"/"+p] = string(g.Marshal())
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
	}
	if len(files) == 0 {
		t.Fatalf("no %s registry of this repository is of a package of %s's %s", l, at, dir)
	}
	return files
}

// rustToyDir is the Rust port's sheets toy's module, in this repository's
// working tree, and rustToyAt the same by its slash path from this
// repository's top.
const rustToyDir, rustToyAt = "../../../rust/crates/hypercase/walkthrough/sheets", "rust/crates/hypercase/walkthrough/sheets"

// langsAt is the corpus root of langsToy, and the directory of its Go
// package, and langsRust the directory of its Rust package.
const langsAt, langsRust = "tutorial/step11", "tutorial/step11/rust"

// langsToy makes a scratch repository of what hypercase view reads of the
// sheets toy's tutorial step 11 in both languages, as one corpus: Go's,
// as toy makes the toy's step 11, its go.mod, each archive and _test.go
// file under tutorial/step11/, and the Go harness directory of its package
// there; and the Rust port's, its package in tutorial/step11/rust/, with
// its tests/ files and its harness directory, whose registry names
// tutorial/step11 as its corpus root. Each archive is the Go toy's with
// each Rust gap line added to the Go toy's gaps, and each language's
// update writes its own files in its own harness directory. The two toys'
// archives write their other sections alike, as the merge checks. All of
// it is uncommitted, with the toy's module root the scratch repository's
// top.
func langsToy(t *testing.T) *gittest.Repo {
	t.Helper()
	return langsToyAt(t, langsAt, langsRust)
}

// langsToyAt makes a scratch repository of the toy's corpus root at, a
// slash path from the toy's module root, in both languages, as one corpus,
// as langsToy makes tutorial step 11's: Go's packages in at and below it,
// and the Rust port's, each in rustAt and below it as it is in at in the
// Rust toy, its registry naming at as its corpus root.
func langsToyAt(t *testing.T, at, rustAt string) *gittest.Repo {
	t.Helper()
	files := map[string]string{}
	read := func(dir, p string) []byte {
		data, err := os.ReadFile(filepath.Join(dir, filepath.FromSlash(p)))
		if err != nil {
			t.Fatal(err)
		}
		return data
	}
	files["go.mod"] = string(read(toyDir, "go.mod"))
	walk := func(dir, root string, add func(p string)) {
		err := fs.WalkDir(os.DirFS(dir), root, func(p string, d fs.DirEntry, err error) error {
			if err != nil || d.IsDir() {
				return err
			}
			add(p)
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
	}
	walk(toyDir, at, func(p string) {
		dir := path.Dir(p)
		switch {
		case strings.HasSuffix(p, ".txtar") && path.Base(path.Dir(dir)) == "testdata":
			files[p] = string(mergeArchives(t, p, read(toyDir, p), read(rustToyDir, p)))
		case strings.HasSuffix(p, "_test.go"):
			files[p] = string(read(toyDir, p))
		}
	})
	walk(rustToyDir, at, func(p string) {
		rel := strings.TrimPrefix(p, at+"/")
		if strings.HasSuffix(p, ".rs") && path.Base(path.Dir(p)) == "tests" {
			files[path.Join(rustAt, rel)] = string(read(rustToyDir, p))
		}
	})
	maps.Copy(files, registriesOf(t, lang.Go, toyAt, at, func(pkg string) string { return pkg }))
	maps.Copy(files, registriesOf(t, rust, rustToyAt, at, func(pkg string) string { return rustAt + strings.TrimPrefix(pkg, at) }))
	g := gittest.New(t)
	g.Write(files)
	return g
}

// rust is the language of the Rust port's hypercase.
const rust = "rust"

// zig is a third language, whose directory of registries langsToy's
// repository can have beside Go's and Rust's.
const zig = "zig"

// withUnwritten gives langsToy's repository g a third language, zig, whose
// package in tutorial/step11/zig, with the Rust package's test files,
// registers what the Rust package does, as a language's harness
// directories can, and whose update hasn't written any of its files. It
// returns the paths of what it writes: each test file, and each harness
// directory.
func withUnwritten(t *testing.T, g *gittest.Repo) []string {
	t.Helper()
	return withUnwrittenAs(t, g, zig)
}

// withUnwrittenAs is withUnwritten with the third language named l, its
// package in tutorial/step11/<l>.
func withUnwrittenAs(t *testing.T, g *gittest.Repo, l string) []string {
	t.Helper()
	files := map[string]string{}
	err := fs.WalkDir(os.DirFS(rustToyDir), langsAt+"/tests", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := os.ReadFile(filepath.Join(rustToyDir, filepath.FromSlash(p)))
		files[langsAt+"/"+l+"/"+strings.TrimPrefix(p, langsAt+"/")] = string(data)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	written := slices.Collect(maps.Keys(files))
	for p, data := range registriesOf(t, rust, rustToyAt, langsAt, func(pkg string) string { return langsAt + "/" + l + strings.TrimPrefix(pkg, langsAt) }) {
		if path.Base(p) != introot.RegistryFile {
			continue
		}
		pkg, ok := introot.PackageOfHarnessDir(path.Base(path.Dir(p)))
		if !ok {
			t.Fatalf("%s is in no harness directory", p)
		}
		files[registry.PathOf(l, pkg)] = data
		written = append(written, registry.DirOf(l, pkg))
	}
	g.Write(files)
	slices.Sort(written)
	return written
}

// withAudit gives langsToy's repository g a test only the language l
// runs: audit, a suite l's registry of tutorial/step11 lists as it does
// evaluate, whose files of each archive of the toy's sheet corpus are l's
// evaluate's, as l's update would write them.
func withAudit(t *testing.T, g *gittest.Repo, l string) {
	t.Helper()
	withAuditAs(t, g, l, "audit")
}

// withAuditAs is withAudit with the test named name.
func withAuditAs(t *testing.T, g *gittest.Repo, l, name string) {
	t.Helper()
	pkg, err := introot.ParsePackage(map[string]string{lang.Go: langsAt, rust: langsRust}[l])
	if err != nil {
		t.Fatal(err)
	}
	p := registry.PathOf(l, pkg)
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(p)))
	if err != nil {
		t.Fatal(err)
	}
	reg, err := registry.Parse(data)
	if err != nil {
		t.Fatal(err)
	}
	i := slices.IndexFunc(reg.Suites, func(s registry.Suite) bool { return s.Name == "evaluate" })
	if i < 0 {
		t.Fatalf("%s lists no suite evaluate", p)
	}
	audit := reg.Suites[i]
	audit.Name, audit.Description = name, name+" evaluates a sheet, as evaluate does, in one language alone."
	reg.Suites = append(reg.Suites, audit)
	g.Write(map[string]string{p: string(reg.Marshal())})
	files := map[string]string{}
	evaluate, of := archive.NewTestID("evaluate", l), archive.NewTestID(name, l)
	matches, err := filepath.Glob(filepath.Join(g.Dir, filepath.FromSlash(langsAt), "testdata", "sheet", "*.txtar"))
	if err != nil {
		t.Fatal(err)
	}
	for _, f := range matches {
		rel, err := filepath.Rel(g.Dir, f)
		if err != nil {
			t.Fatal(err)
		}
		a := archive.Parse(merged(t, g, filepath.ToSlash(rel)))
		for _, sec := range slices.Clone(a.Sections) {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatal(err)
			}
			if m.Top() == archive.Out && m.Test() == evaluate {
				a.Sections = append(a.Sections, archive.Section{Name: m.Input().Out(of, m.Path()).String(), Data: sec.Data})
			}
		}
		files[filepath.ToSlash(rel)] = string(a.Place().Format())
	}
	write(t, g, files)
}

// treeOf returns the files of g's working tree, by slash path from its
// top, and nothing of its .git.
func treeOf(t *testing.T, g *gittest.Repo) map[string]string {
	t.Helper()
	files := map[string]string{}
	err := fs.WalkDir(os.DirFS(g.Dir), ".", func(p string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return err
		case d.IsDir() && p == ".git":
			return fs.SkipDir
		case d.IsDir():
			return nil
		}
		data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(p)))
		files[p] = string(data)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	return files
}

// becomes makes g's working tree h's: it writes each of h's files in g,
// and removes each of g's that h hasn't.
func becomes(t *testing.T, g, h *gittest.Repo) {
	t.Helper()
	files := treeOf(t, h)
	for p := range treeOf(t, g) {
		if _, ok := files[p]; !ok {
			g.Remove(p)
		}
	}
	g.Write(files)
}

// merged returns the archive at p, a slash path from the top of g, merged
// with the members of its packed file in each harness directory that the
// registries of its corpus root say each package's update writes, as subtree.ReadDeclared
// merges them.
func merged(t testing.TB, g *gittest.Repo, p string) []byte {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(p)))
	if err != nil {
		t.Fatal(err)
	}
	parts := strings.Split(p, "/")
	corpus, name := parts[len(parts)-2], strings.TrimSuffix(parts[len(parts)-1], ".txtar")
	d, err := registry.ReadDeclared(os.DirFS(g.Dir), dirAt(path.Join(append([]string{"."}, parts[:len(parts)-3]...)...)), false)
	if err != nil {
		t.Fatal(err)
	}
	a, _, err := subtree.ReadDeclared(os.DirFS(g.Dir), d, corpus, name, archive.Parse(data))
	if err != nil {
		t.Fatal(err)
	}
	return a.Format()
}

// write writes files to the repository as g.Write does, then moves each
// section an update writes out of each archive among them, into the
// archive's packed file in the harness directory of the package whose
// update writes it, by the registries in
// the repository, as an update leaves it: a perturbation's variant's
// input in its owner's, a hypercase's files in its test's owner's, and the
// rest in the first registry's of the file's language. So a fixture can
// give a hypercase's files in its archive, and gives all of them: an archive
// with any such file loses what its directory in each harness directory
// had. An archive that doesn't end with a newline stays as it is, as one
// whose name Go ignores, starting with . or _, does, and one under a
// corpus root whose registries can't be read: no command reads an archive
// there.
func write(t testing.TB, g *gittest.Repo, files map[string]string) {
	t.Helper()
	g.Write(files)
	declared := map[string]*registry.Declared{}
	moved := map[string]string{}
	members := map[string]map[string][]byte{} // by packed file: the members to write, by name
	for _, p := range slices.Sorted(maps.Keys(files)) {
		parts := strings.Split(p, "/")
		i := len(parts) - 3
		name, isArchive := strings.CutSuffix(parts[len(parts)-1], ".txtar")
		if i < 0 || parts[i] != "testdata" || !isArchive || strings.ContainsAny(name[:1], "._") || !archive.ValidCorpusDir(parts[i+1]) || !strings.HasSuffix(files[p], "\n") {
			continue
		}
		c, corpus := path.Join(append([]string{"."}, parts[:i]...)...), parts[i+1]
		d, read := declared[c]
		if !read {
			d, _ = registry.ReadDeclared(os.DirFS(g.Dir), dirAt(c), false)
			declared[c] = d
		}
		if d == nil || len(d.Regs) == 0 {
			continue
		}
		a := archive.Parse([]byte(files[p]))
		hand := &archive.Archive{Comment: a.Comment}
		for _, sec := range a.Sections {
			m, err := archive.ParseMember(sec.Name)
			if err != nil || m.HandWritten() {
				hand.Sections = append(hand.Sections, sec)
				continue
			}
			w := writerOf(t, d, corpus, m)
			file := registry.DirOf(w.Lang, w.Dir) + "/" + subtree.PackedFile(corpus, name)
			if members[file] == nil {
				members[file] = map[string][]byte{}
			}
			members[file][m.HarnessPath()] = sec.Data
		}
		if len(hand.Sections) < len(a.Sections) {
			removeHarnessed(t, g, corpus, name)
		}
		moved[p] = string(hand.Format())
	}
	for file, ms := range members {
		data, err := subtree.Pack(ms)
		if err != nil {
			t.Fatal(err)
		}
		moved[file] = string(data)
	}
	g.Write(moved)
}

// removeHarnessed removes the packed file of the archive of the given name
// in the corpus from every harness directory in the repository.
func removeHarnessed(t testing.TB, g *gittest.Repo, corpus, name string) {
	t.Helper()
	files, err := filepath.Glob(filepath.Join(g.Dir, filepath.FromSlash(introot.Registries), "*", "*", filepath.FromSlash(subtree.PackedFile(corpus, name))))
	if err != nil {
		t.Fatal(err)
	}
	for _, f := range files {
		if err := os.Remove(f); err != nil {
			t.Fatal(err)
		}
	}
}

// writerOf returns the registry, of d, of the package whose update writes
// the file of the member m of an archive of the corpus, as write says.
func writerOf(t testing.TB, d *registry.Declared, corpus string, m archive.Member) registry.Reg {
	t.Helper()
	in, l := m.Input(), m.Test().Lang()
	if top := m.Top(); in.Kind() == archive.Perturbation && (top == archive.In || top == archive.Delete || top == archive.Declined) {
		l = in.Lang()
		if c := d.Corpus(corpus); c != nil {
			for _, cp := range c.Perturbations {
				if cp.ID == in {
					return cp.Owner
				}
			}
		}
	} else if test := d.Test(m.Test()); test != nil && test.Owner != nil {
		return *test.Owner
	}
	for _, g := range d.Regs {
		if g.Lang == l {
			return g
		}
	}
	t.Fatalf("no %s registry for the harness directory of %s", l, m)
	return registry.Reg{}
}

// dirAt returns the directory dir, a slash path from the top.
func dirAt(dir string) introot.RepoDir {
	d, err := introot.ParseRepoDir(dir)
	if err != nil {
		panic(err)
	}
	return d
}

// rewriteToy rewrites the files of langsToy's repository g by kind: each
// registry by reg, given the language it is of, each archive, merged with
// its files in every harness directory, by arc, and each line of each
// cross-check's findings that keep rejects. Each archive's files go back
// to the harness directories of the packages whose updates write them, as
// write puts them, by the registries reg leaves.
func rewriteToy(t *testing.T, g *gittest.Repo, reg func(l string, r *registry.Registry), arc func(p string, a *archive.Archive), keep func(line string) bool) {
	t.Helper()
	files, archives := map[string]string{}, map[string]string{}
	for p, data := range treeOf(t, g) {
		parts := strings.Split(p, "/")
		switch {
		case strings.HasPrefix(p, introot.Registries+"/") && len(parts) == 5 && parts[4] == introot.RegistryFile:
			r, err := registry.Parse([]byte(data))
			if err != nil {
				t.Fatal(err)
			}
			reg(parts[2], r)
			files[p] = string(r.Marshal())
		case strings.HasSuffix(p, ".txtar"):
			a := archive.Parse(merged(t, g, p))
			arc(p, a)
			archives[p] = string(a.Place().Format())
		case strings.HasPrefix(p, introot.Registries+"/") && len(parts) == 6 && parts[4] == archive.ChecksDir:
			var kept []string
			for _, l := range strings.SplitAfter(data, "\n") {
				if keep(l) {
					kept = append(kept, l)
				}
			}
			files[p] = strings.Join(kept, "")
		}
	}
	g.Write(files)
	write(t, g, archives)
}

// withoutPerturbations takes the perturbation looped of each language of
// langs out of langsToy's repository g: out of the language's registries,
// out of each archive's files, with its variants', and out of each
// cross-check's findings, as the updates would write them. Taken out of
// both languages, it leaves each test's base case of an input that has no
// hand-written variant one member, the input itself.
func withoutPerturbations(t *testing.T, g *gittest.Repo, langs ...string) {
	t.Helper()
	rewriteToy(t, g, func(l string, r *registry.Registry) {
		if slices.Contains(langs, l) {
			for i := range r.Formats {
				r.Formats[i].Perturbations = nil
			}
		}
	}, func(p string, a *archive.Archive) {
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatalf("%s: %v", p, err)
			}
			return m.Input().Kind() == archive.Perturbation && slices.Contains(langs, m.Input().Lang())
		})
	}, func(line string) bool {
		c, _, _ := strings.Cut(line, "#")
		return !slices.ContainsFunc(langs, func(l string) bool { return strings.Contains(c, "/perturbation/") && strings.HasSuffix(c, "/"+l) })
	})
}

// withoutLang takes the language l out of langsToy's repository g: its
// harness directories, with its registries and the files of its tests and
// of its perturbation's variants, its lines in each archive's gaps, and
// its hypercases in each cross-check's findings, as removing its package would
// leave them.
func withoutLang(t *testing.T, g *gittest.Repo, l string) {
	t.Helper()
	ofLang := func(field string) bool { return strings.HasSuffix(field, "/"+l) }
	rewriteToy(t, g, func(string, *registry.Registry) {}, func(p string, a *archive.Archive) {
		var kept []archive.Section
		for _, sec := range a.Sections {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatalf("%s: %v", p, err)
			}
			switch {
			case (m.Top() == archive.Out || m.Top() == archive.Via) && m.Test().Lang() == l,
				m.Input().Kind() == archive.Perturbation && m.Input().Lang() == l:
			case m.Top() == archive.Gaps:
				var lines []string
				for _, line := range strings.SplitAfter(string(sec.Data), "\n") {
					if field, _, _ := strings.Cut(line, " "); !ofLang(field) {
						lines = append(lines, line)
					}
				}
				sec.Data = []byte(strings.Join(lines, ""))
				kept = append(kept, sec)
			default:
				kept = append(kept, sec)
			}
		}
		a.Sections = kept
	}, func(line string) bool { return !ofLang(strings.TrimSpace(line)) })
	g.Remove(introot.Registries + "/" + l)
}

// mergeArchives returns the archive at p in both languages, from the Go
// toy's, goData, and the Rust toy's, rustData, which have only what people
// write: Go's, with the Rust archive's gap lines after Go's. It fails where
// the two archives differ otherwise: in their comments, or in a section but
// the gaps.
func mergeArchives(t *testing.T, p string, goData, rustData []byte) []byte {
	t.Helper()
	a, r := archive.Parse(goData), archive.Parse(rustData)
	if !bytes.Equal(a.Comment, r.Comment) {
		t.Fatalf("%s: the Go toy's and the Rust toy's comments differ", p)
	}
	for _, sec := range r.Sections {
		m, err := archive.ParseMember(sec.Name)
		if err != nil {
			t.Fatalf("%s: %v", p, err)
		}
		mine, ok := a.Section(sec.Name)
		switch {
		case m.Top() == archive.Gaps && ok:
			for i := range a.Sections {
				if a.Sections[i].Name == sec.Name {
					a.Sections[i].Data = append(slices.Clone(mine), sec.Data...)
				}
			}
		case !ok || !bytes.Equal(mine, sec.Data):
			t.Fatalf("%s: the Go toy's and the Rust toy's archives write %s otherwise", p, sec.Name)
		}
	}
	return a.Place().Format()
}

// serve builds the view of the toy's step 11 in g, given a base or not,
// and serves its page; it returns the page's URL and the model the page
// shows.
func serve(t *testing.T, g *gittest.Repo, base string) (string, *view.Model) {
	t.Helper()
	return serveAt(t, g, "step11", base)
}

// serveAt builds the view of the corpus root at dir in g, given a base or
// not, and serves its page, as serve does.
func serveAt(t *testing.T, g *gittest.Repo, dir, base string) (string, *view.Model) {
	t.Helper()
	m, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(g.Dir, filepath.FromSlash(dir)), Env: gittest.Env(), Base: base})
	if err != nil {
		t.Fatal(err)
	}
	return servePage(t, m), m
}

// servePage serves the page of a model, and returns its URL.
func servePage(t *testing.T, m *view.Model) string {
	t.Helper()
	var b bytes.Buffer
	if err := page.Write(&b, m); err != nil {
		t.Fatal(err)
	}
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/" {
			http.NotFound(w, r)
			return
		}
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		w.Write(b.Bytes())
	}))
	t.Cleanup(ts.Close)
	return ts.URL + "/"
}

// tab opens a tab of the browser for the test, which closes when the test
// ends, its viewport a desktop's window, of a width at which the hypercase
// modal's panes stand side by side. An exception the page's script throws
// and doesn't catch fails the test. It has no limit of its own, as TestMain
// says.
func tab(t *testing.T) context.Context {
	t.Helper()
	return tabSized(t, 1400, 900)
}

// tabSized opens a tab as tab does, its viewport of a width and height.
func tabSized(t *testing.T, width, height int64) context.Context {
	t.Helper()
	ctx, cancel := chromedp.NewContext(browser)
	msgs := chromedp.Console(ctx)
	var thrown []string
	done := make(chan struct{})
	go func() {
		defer close(done)
		for msg, err := range msgs {
			if err != nil {
				return
			}
			if msg.IsException() {
				thrown = append(thrown, msg.Text)
			}
		}
	}()
	t.Cleanup(func() {
		// A round trip first, so that the page's events before it are in.
		chromedp.Run(ctx, chromedp.Evaluate[chromedp.Void](`0`))
		cancel()
		<-done
		for _, x := range thrown {
			t.Errorf("the page's script threw: %s", x)
		}
	})
	if err := chromedp.Do(ctx, chromedp.EmulateViewport(width, height)); err != nil {
		t.Fatal(err)
	}
	return ctx
}
