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
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/chromedp/chromedp"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/report"
	introot "github.com/sdboyer/hypercase/internal/root"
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
// archive, findings file and _test.go file under step11/, and the registry
// of each package there, as they are in this repository's working tree,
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
			strings.HasSuffix(p, ".txt") && path.Base(dir) == "checks",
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

// toyRegistries returns the Go registries, in this repository's working
// tree, of the toy's packages in dir or below it, a slash path from the
// toy's module root, each as it is in a repository whose top is the toy's
// module root: at the path that names its package from there, recording
// its corpus root's path from there.
func toyRegistries(t *testing.T, dir string) map[string]string {
	t.Helper()
	// fromToy returns p, a slash path from this repository's top, from the
	// toy's module root, if it is there or below it.
	fromToy := func(p string) (string, bool) {
		if p == toyAt {
			return ".", true
		}
		return strings.CutPrefix(p, toyAt+"/")
	}
	regs := filepath.Join(hcTop, filepath.FromSlash(introot.Registries), lang.Go)
	entries, err := os.ReadDir(regs)
	if err != nil {
		t.Fatal(err)
	}
	files := map[string]string{}
	for _, e := range entries {
		pkg, ok := introot.PackageOfFile(e.Name())
		if !ok {
			continue
		}
		rel, ok := fromToy(pkg.Dir())
		if !ok || rel != dir && !strings.HasPrefix(rel, dir+"/") {
			continue
		}
		data, err := os.ReadFile(filepath.Join(regs, e.Name()))
		if err != nil {
			t.Fatal(err)
		}
		g, err := registry.Parse(data)
		if err != nil {
			t.Fatalf("the registry %s: %v", e.Name(), err)
		}
		c, ok := fromToy(g.CorpusRoot.Dir())
		if !ok {
			t.Fatalf("the registry %s names the corpus root %s, outside the toy", e.Name(), g.CorpusRoot)
		}
		if g.CorpusRoot, err = introot.ParseRepoDir(c); err != nil {
			t.Fatal(err)
		}
		at, err := introot.ParsePackage(rel)
		if err != nil {
			t.Fatal(err)
		}
		files[registry.PathOf(lang.Go, at)] = string(g.Marshal())
	}
	if len(files) == 0 {
		t.Fatalf("no Go registry of this repository is of a package of the toy's %s", dir)
	}
	return files
}

// serve builds the view of the toy's step 11 in g, given a base or not,
// and serves its page; it returns the page's URL and the model the page
// shows.
func serve(t *testing.T, g *gittest.Repo, base string) (string, *view.Model) {
	t.Helper()
	m, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(g.Dir, "step11"), Env: gittest.Env(), Base: base})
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
// ends, its viewport a desktop's window, of a width at which the case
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
