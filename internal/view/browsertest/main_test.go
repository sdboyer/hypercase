// Package browsertest tests the script of hypercase view's page in a
// headless Chrome: what the page does when a reader clicks, drags, points
// and presses keys. It is a module of its own, so that hypercase's module
// never requires the browser's driver, and it requires hypercase by a
// replace of its own, which no module that requires hypercase sees.
package browsertest

import (
	"bytes"
	"context"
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

// startLimit is how long TestMain waits for Chrome to answer once it has
// started, where chromedp's default is 30s. A machine's first start of
// Chrome reads about 300MB of the browser from its disk. On a CI runner
// that has just booted, whose disk reads them slowly, 50 first starts took
// from 1s to 44s, and every start after the first about 0.2s. The limit is
// near three times the slowest, and still fails a Chrome that never
// answers.
const startLimit = 2 * time.Minute

// TestMain starts one headless Chrome for every test, and fails the run
// where it can't: a machine with no Chrome fails these tests, and never
// skips them. Its sandbox is off, as a CI runner's kernel can refuse it,
// and every page it opens is one a test wrote.
func TestMain(m *testing.M) {
	page.NoMatchTimeouts()
	opts := append(chromedp.DefaultExecAllocatorOptions[:], chromedp.NoSandbox, chromedp.StartTimeout(startLimit))
	if os.Getenv("STARTDIAG_DEFAULT_LIMIT") != "" { // STARTDIAG: temporary
		opts = opts[:len(opts)-1]
	}
	actx, cancelAlloc := chromedp.NewExecAllocator(context.Background(), opts...)
	ta := &startdiagTimed{Allocator: chromedp.FromContext(actx).Allocator} // STARTDIAG
	tctx, _ := chromedp.NewAllocatorContext(actx, ta)                      // STARTDIAG
	ctx, cancel := chromedp.NewContext(tctx)
	err := chromedp.Do(ctx)
	startdiagReport(ta.d, err) // STARTDIAG
	if err != nil {
		fmt.Fprintf(os.Stderr, "browsertest: starting Chrome: %v\nThese tests drive the view's page in Chrome or Chromium, installed where chromedp looks for it.\n", err)
		cancel()
		cancelAlloc()
		os.Exit(1)
	}
	browser = ctx
	code := m.Run()
	cancel()
	cancelAlloc()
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
	return ts.URL + "/", m
}

// tab opens a tab of the browser for the test, which closes when the test
// ends, its viewport a desktop's window, of a width at which the case
// modal's panes stand side by side. An exception the page's script throws
// and doesn't catch fails the test.
func tab(t *testing.T) context.Context {
	t.Helper()
	return tabSized(t, 1400, 900)
}

// tabSized opens a tab as tab does, its viewport of a width and height.
func tabSized(t *testing.T, width, height int64) context.Context {
	t.Helper()
	ctx, cancelTime := context.WithTimeout(browser, 20*time.Second)
	ctx, cancel := chromedp.NewContext(ctx)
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
		cancelTime()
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

// STARTDIAG: temporary timing of Chrome's start, deleted before the merge.
type startdiagTimed struct {
	chromedp.Allocator
	d time.Duration
}

func (t *startdiagTimed) Allocate(ctx context.Context, opts ...chromedp.BrowserOption) (*chromedp.Browser, error) {
	t0 := time.Now()
	b, err := t.Allocator.Allocate(ctx, opts...)
	t.d = time.Since(t0)
	return b, err
}

func startdiagReport(d time.Duration, err error) {
	limit := startLimit.String()
	if os.Getenv("STARTDIAG_DEFAULT_LIMIT") != "" {
		limit = "chromedp's default"
	}
	line := fmt.Sprintf("STARTDIAG TestMain: Chrome answered after %.2fs, the limit %s, err=%v\n", d.Seconds(), limit, err)
	fmt.Fprint(os.Stderr, line)
	if f := os.Getenv("STARTDIAG_OUT"); f != "" {
		os.WriteFile(f, []byte(line), 0o644)
	}
}
