// Package browsertest tests the script of hypercase view's page in a
// headless Chrome: what the page does when a reader clicks, drags, points
// and presses keys. It is a module of its own, so that hypercase's module
// never requires the browser's driver, and it requires hypercase by a
// replace of its own, which no module that requires hypercase sees.
package browsertest

import (
	"bytes"
	"context"
	"flag"
	"fmt"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"os"
	"path"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/chromedp/chromedp"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/report"
	"github.com/sdboyer/hypercase/internal/view"
	"github.com/sdboyer/hypercase/internal/view/page"
)

// browser is the context of the Chrome every test opens its tabs in.
var browser context.Context

// TestMain starts one headless Chrome for every test, and fails the run
// where it can't: a machine with no Chrome fails these tests, and never
// skips them. Its sandbox is off, as a CI runner's kernel can refuse it,
// and every page it opens is one a test wrote.
//
// No wait here has a limit of its own: a slow machine makes the tests
// slow, never failed. The run's -timeout is the one limit. It bounds the
// browser's context, which Chrome's start, every tab and every wait
// inherit, so only a hang reaches it. The test binary's own alarm starts
// with the tests, after Chrome has started, so the browser's context ends
// a tenth of the -timeout before the alarm can go off, so that a test that
// hangs fails with where it waited, not with the panic of the whole binary.
func TestMain(m *testing.M) {
	flag.Parse()
	page.NoMatchTimeouts()
	base, cancelRun := context.Background(), context.CancelFunc(func() {})
	if limit := flag.Lookup("test.timeout").Value.(flag.Getter).Get().(time.Duration); limit > 0 {
		base, cancelRun = context.WithTimeout(base, limit-limit/10)
	}
	opts := append(chromedp.DefaultExecAllocatorOptions[:], chromedp.NoSandbox, chromedp.StartTimeout(0))
	actx, cancelAlloc := chromedp.NewExecAllocator(base, opts...)
	ctx, cancel := chromedp.NewContext(actx)
	if err := chromedp.Do(ctx); err != nil {
		fmt.Fprintf(os.Stderr, "browsertest: starting Chrome: %v\nThese tests drive the view's page in Chrome or Chromium, installed where chromedp looks for it.\n", err)
		cancel()
		cancelAlloc()
		cancelRun()
		os.Exit(1)
	}
	browser = ctx
	code := m.Run()
	cancel()
	cancelAlloc()
	cancelRun()
	os.Exit(code)
}

// toyDir is the sheets toy's module, in this repository's working tree.
const toyDir = "../../../walkthrough/sheets"

// toy makes a scratch repository of what hypercase view reads of the
// sheets toy's step 11, as cmd/hypercase's tests make it: its go.mod, and
// each registry, archive and findings file under step11/, as they are in
// this repository's working tree, uncommitted.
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
		case path.Base(p) == registry.Name && path.Base(dir) == "testdata",
			strings.HasSuffix(p, ".txtar") && path.Base(path.Dir(dir)) == "testdata",
			strings.HasSuffix(p, ".txt") && path.Base(dir) == "checks":
			add(p)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	g := gittest.New(t)
	g.Write(files)
	return g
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
