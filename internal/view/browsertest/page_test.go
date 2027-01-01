package browsertest

import (
	"context"
	"encoding/json"
	"fmt"
	"maps"
	"math"
	"net/url"
	"os"
	"path"
	"path/filepath"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"testing"

	"github.com/chromedp/cdproto/input"
	cdppage "github.com/chromedp/cdproto/page"
	"github.com/chromedp/chromedp"
	"github.com/chromedp/chromedp/kb"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/report"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/view"
	"golang.org/x/tools/txtar"
)

// modal is what the hypercase modal shows, as the page has it.
type modal struct {
	// Open records that the modal is open, and Address, L, R and Dm are
	// what the page's hash keeps of it: its hypercase's address, its handles'
	// stages and its diff, each "" where the hash has none.
	Open    bool   `json:"open"`
	Address string `json:"address"`
	L       string `json:"l"`
	R       string `json:"r"`
	Dm      string `json:"dm"`
	// At are the handles' slots on the rail, from 0, each -1 where the
	// rail has no such handle.
	At [2]int `json:"at"`
	// Panes are its panes, left first, each its files' paths.
	Panes [][]string `json:"panes"`
	// Modes are the diffs its toolbar offers, and Mode the one it shows.
	Modes []string `json:"modes"`
	Mode  string   `json:"mode"`
	// Selected is the title of the matrix's entry the modal's hypercase is
	// outlined in.
	Selected string `json:"selected"`
}

const modalJS = `(() => {
  const d = document.getElementById('hypercase'), q = new URLSearchParams(location.hash.slice(1));
  const at = s => { const e = d.querySelector('[data-handle="' + s + '"]'); return e ? Number(e.getAttribute('aria-valuenow')) - 1 : -1; };
  const on = d.querySelector('[data-set="dm"].on'), sel = document.querySelector('#matrix td.sel');
  return {
    open: d.open, address: q.get('hypercase') || '', l: q.get('l') || '', r: q.get('r') || '', dm: q.get('dm') || '',
    at: [at('l'), at('r')],
    panes: [...d.querySelectorAll('.pane')].map(p => [...p.querySelectorAll(':scope > details.sf > summary > code')].map(c => c.textContent)),
    modes: [...d.querySelectorAll('[data-set="dm"]')].map(b => b.dataset.v),
    mode: on ? on.dataset.v : '',
    selected: sel ? sel.title : '',
  };
})()`

// shown reads the modal.
func shown(t *testing.T, ctx context.Context) modal {
	t.Helper()
	m, err := chromedp.Run(ctx, chromedp.Evaluate[modal](modalJS))
	if err != nil {
		t.Fatal(err)
	}
	return m
}

// load opens a URL in the tab as a new document, as a link from
// elsewhere does: a navigation that changes only a URL's hash keeps the
// document, and the page reads its hash only as it loads.
func load(u string) chromedp.Action[chromedp.Void] {
	return chromedp.Steps(chromedp.Navigate("about:blank"), chromedp.Navigate(u))
}

// do runs actions, and fails the test on an error.
func do(t *testing.T, ctx context.Context, actions ...chromedp.Action[chromedp.Void]) {
	t.Helper()
	if err := chromedp.Do(ctx, actions...); err != nil {
		t.Fatal(err)
	}
}

// eval evaluates a script on the page, and fails the test on an error.
func eval[T any](t *testing.T, ctx context.Context, js string) T {
	t.Helper()
	v, err := chromedp.Run(ctx, chromedp.Evaluate[T](js))
	if err != nil {
		t.Fatalf("%s: %v", js, err)
	}
	return v
}

// until waits until a script's value on the page is true, and reports
// whether it came true. It has no limit of its own: a script that never
// comes true waits until the tab's context ends, at the run's -timeout, as
// TestMain says. An error evaluating the script, or the context's end,
// fails the test, which goes on, and until reports false. Like eval, it
// evaluates the script in the document the tab shows, where chromedp's
// Poll names the execution context chromedp has recorded for the tab.
// With chromedp made to update that record late, Poll failed just after
// a load with "Cannot find context with specified id", and until didn't
// (#184).
func until(t testing.TB, ctx context.Context, js string) bool {
	t.Helper()
	if err := within(ctx, js); err != nil {
		t.Errorf("waiting for %s: %v", js, err)
		return false
	}
	return true
}

// within evaluates a script on the page until its value is true. It errs
// only when evaluating the script does, or when ctx ends first. The script
// is the body of a function defined outside the loop, so it sees none of
// the loop's names, and a // comment at its end ends with its line. Each
// wait ends at the next frame or after 20ms, whichever comes first, so the
// loop still runs on a page that draws no frames.
func within(ctx context.Context, js string) error {
	_, err := chromedp.Run(ctx, chromedp.Evaluate[chromedp.Void](`(async (ok) => {
  while (!ok()) {
    await new Promise(r => { requestAnimationFrame(r); setTimeout(r, 20); });
  }
})(() => (
`+js+`
))`, chromedp.EvalAwaitPromise))
	return err
}

// jsString is s as a JavaScript string's literal.
func jsString(s string) string {
	b, _ := json.Marshal(s)
	return string(b)
}

// center scrolls the element a selector picks into view, and returns the
// middle of its box, in the viewport.
func center(t *testing.T, ctx context.Context, sel string) (float64, float64) {
	t.Helper()
	xy := eval[[2]float64](t, ctx, `(() => { const e = document.querySelector(`+jsString(sel)+`); e.scrollIntoView({ block: 'nearest', inline: 'nearest' }); const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`)
	return xy[0], xy[1]
}

// pointAt moves the mouse to the middle of the element a selector picks.
func pointAt(t *testing.T, ctx context.Context, sel string) {
	t.Helper()
	x, y := center(t, ctx, sel)
	do(t, ctx, chromedp.MouseEvent(input.DispatchMouseEventTypeMouseMoved, x, y))
}

// entry is a selector for the matrix's entry of an input's archive's row
// for the test named test, which runs in Go alone there.
func entry(archive, test string) string {
	pop, _ := json.Marshal([]string{"input", archive})
	return `#matrix tr:has(th.rh button[data-pop='` + string(pop) + `']) td[title*=" × ` + test + ` in go"]`
}

// opener is a selector for a button that opens a hypercase, by its
// [archive, input, test], test "" for an input view.
func opener(archive, input, test string) string {
	k, _ := json.Marshal([]string{archive, input, test})
	return `[data-open='` + string(k) + `']`
}

// todo is the page's URL with a hash that shows the to-do view, which the
// page shows a switch away from the matrix it opens on.
func todo(page string) string { return page + "#view=todo" }

// link is the page's URL with a hash that opens a hypercase by its address,
// with its handles' stages where given.
func link(page, address, l, r string) string {
	q := []string{"hypercase=" + url.QueryEscape(address)}
	if l != "" {
		q = append(q, "l="+url.QueryEscape(l))
	}
	if r != "" {
		q = append(q, "r="+url.QueryEscape(r))
	}
	return page + "#" + strings.Join(q, "&")
}

// rowOf is the model's row of an input.
func rowOf(t *testing.T, m *view.Model, input string) view.Row {
	t.Helper()
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			if r.Input == input {
				return r
			}
		}
	}
	t.Fatalf("the model has no input %s", input)
	return view.Row{}
}

// goTest is the test named name, in Go, as the model and the page write
// it.
func goTest(name string) string { return archive.NewTestID(name, lang.Go).String() }

// goTests are the tests named names, in Go.
func goTests(names ...string) []string {
	out := make([]string, len(names))
	for i, n := range names {
		out[i] = goTest(n)
	}
	return out
}

// address is the address of an input's hypercase of the test named test, in Go.
func address(input, test string) string { return fmt.Sprintf("%s#%s", input, goTest(test)) }

// outStage is the ID of the stage of a test's hypercase, the test named, in Go.
func outStage(test string) string {
	return strings.TrimSuffix(archive.InputID{}.OutDir(archive.NewTestID(test, lang.Go)), "/")
}

// The sections of the toy's archives that tests edit: calc's stdout.txt
// and import's product's sheet/A1, each in Go.
var (
	calcStdout = archive.InputID{}.Out(archive.NewTestID("calc", lang.Go), "stdout.txt").String()
	importA1   = archive.InputID{}.Via(archive.NewTestID("import", lang.Go), "sheet/A1").String()
)

// hypercaseOf is the model's hypercase of an input's row for the test named test, in
// Go.
func hypercaseOf(t *testing.T, r view.Row, test string) view.Hypercase {
	t.Helper()
	for _, c := range r.Hypercases {
		if c.Test == goTest(test) {
			return c
		}
	}
	t.Fatalf("%s has no hypercase of %s", r.Input, test)
	return view.Hypercase{}
}

// stagesOf are the IDs of a hypercase's first path's stages, as its rail
// shows them.
func stagesOf(t *testing.T, c view.Hypercase) []string {
	t.Helper()
	if len(c.Paths) == 0 {
		t.Fatalf("%s has no path", c.Address)
	}
	return c.Paths[0]
}

// filesOf are the paths of a row's stage's files.
func filesOf(t *testing.T, r view.Row, stage string) []string {
	t.Helper()
	var ps []string
	for _, f := range stageOf(t, r, stage).Files {
		ps = append(ps, f.Path)
	}
	return ps
}

// TestOpenFromMatrix: a click on an input's entry for a test, which has
// one hypercase, opens that hypercase in the modal, outlines the entry, and puts
// the hypercase's address in the hash; Escape closes it, and the hash then
// names no hypercase.
func TestOpenFromMatrix(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	r := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, r, "evaluate")
	ctx := tab(t)
	do(t, ctx, load(page), chromedp.Click(chromedp.CSS(entry(r.Archive, "evaluate"))))
	got := shown(t, ctx)
	if !got.Open || got.Address != c.Address {
		t.Fatalf("after a click on the entry, the modal shows %+v, want it open on %s", got, c.Address)
	}
	if !strings.Contains(got.Selected, " × evaluate in go") {
		t.Errorf("the matrix outlines the entry %q, want the one clicked", got.Selected)
	}
	stages := stagesOf(t, c)
	if n := len(stages); got.At != [2]int{n - 2, n - 1} {
		t.Errorf("the handles are at %v, want the path's last two stages, %d and %d", got.At, n-2, n-1)
	}
	want := [][]string{filesOf(t, r, stages[len(stages)-2]), filesOf(t, r, stages[len(stages)-1])}
	if !slices.EqualFunc(got.Panes, want, slices.Equal) {
		t.Errorf("the panes show %q, want the last two stages' files, %q", got.Panes, want)
	}
	// A dialog's close event comes as a task of its own, after the key's.
	do(t, ctx, chromedp.KeyEvent(kb.Escape))
	if !until(t, ctx, `!document.getElementById('hypercase').open && !new URLSearchParams(location.hash.slice(1)).has('hypercase')`) {
		t.Errorf("after Escape, the modal shows %+v, want it closed and the hash naming no hypercase", shown(t, ctx))
	}
}

// TestOpenFromLink: a link whose hash names a hypercase by its address opens
// it as the page loads, its handles at the stages the hash names; one
// whose matrix state asks for a click on a base case's entry opens the
// hypercase the click opens.
func TestOpenFromLink(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	r := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, r, "evaluate")
	stages := stagesOf(t, c)
	ctx := tab(t)

	do(t, ctx, load(link(page, c.Address, "", "")))
	if got := shown(t, ctx); !got.Open || got.Address != c.Address || got.At != [2]int{len(stages) - 2, len(stages) - 1} {
		t.Errorf("a link to %s opens %+v, want that hypercase, its handles at the path's last two stages", c.Address, got)
	}

	do(t, ctx, load(link(page, c.Address, stages[0], stages[2])))
	got := shown(t, ctx)
	if !got.Open || got.Address != c.Address || got.At != [2]int{0, 2} {
		t.Errorf("a link to %s with l=%s and r=%s opens %+v, want its handles at 0 and 2", c.Address, stages[0], stages[2], got)
	}
	want := [][]string{filesOf(t, r, stages[0]), filesOf(t, r, stages[2])}
	if !slices.EqualFunc(got.Panes, want, slices.Equal) {
		t.Errorf("the panes show %q, want %q", got.Panes, want)
	}

	act, _ := json.Marshal(map[string]any{"act": map[string]any{"hypercase": []string{r.Archive, goTest("evaluate")}}})
	do(t, ctx, load(page+"#m="+url.QueryEscape(string(act))))
	if got := shown(t, ctx); !got.Open || got.Address != c.Address {
		t.Errorf("a link asking for a click on %s's base case of evaluate opens %+v, want %s", r.Archive, got, c.Address)
	}
}

// TestHandles: each handle moves by a click on a slot of its track, by a
// click on a stage's node, by a drag along its track, and, focused, by
// the arrow keys, Home and End; the left handle stays before the right,
// and the hash keeps where each is.
func TestHandles(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	row := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, row, "evaluate")
	stages := stagesOf(t, c)
	n := len(stages)
	if n < 5 {
		t.Fatalf("%s's path has %d stages, and the test needs five", c.Address, n)
	}
	ctx := tab(t)
	do(t, ctx, load(link(page, c.Address, "", "")))
	at := func(what string, l, r int) {
		t.Helper()
		got := shown(t, ctx)
		if got.At != [2]int{l, r} || got.L != stages[l] || got.R != stages[r] {
			t.Errorf("after %s, the handles are at %v, the hash's l=%q and r=%q; want %d and %d, %s and %s", what, got.At, got.L, got.R, l, r, stages[l], stages[r])
		}
		if len(got.Panes) != 2 || !slices.Equal(got.Panes[0], filesOf(t, row, stages[l])) || !slices.Equal(got.Panes[1], filesOf(t, row, stages[r])) {
			t.Errorf("after %s, the panes show %q, want the files of %s and %s", what, got.Panes, stages[l], stages[r])
		}
	}
	slot := func(side string, i int) string {
		return `#hypercase [data-slot="` + side + `"][data-i="` + strconv.Itoa(i) + `"]`
	}

	do(t, ctx, chromedp.Click(chromedp.CSS(slot("l", 1))))
	at("a click on the left track's second slot", 1, n-1)
	do(t, ctx, chromedp.Click(chromedp.CSS(slot("r", 1))))
	at("a click on the right track's slot of the left handle", 1, 2)
	do(t, ctx, chromedp.Click(chromedp.CSS(`#hypercase [data-node="0"]`)))
	at("a click on the first stage's node, before the left handle", 0, 2)
	do(t, ctx, chromedp.Click(chromedp.CSS(`#hypercase [data-node="4"]`)))
	at("a click on the last stage's node, after the right handle", 0, 4)

	do(t, ctx, chromedp.Focus(chromedp.CSS(`#hypercase [data-handle="r"]`)), chromedp.KeyEvent(kb.ArrowLeft))
	at("ArrowLeft on the right handle", 0, 3)
	do(t, ctx, chromedp.KeyEvent(kb.ArrowLeft), chromedp.KeyEvent(kb.ArrowLeft), chromedp.KeyEvent(kb.ArrowLeft))
	at("ArrowLeft past the left handle", 0, 1)
	do(t, ctx, chromedp.KeyEvent(kb.End))
	at("End on the right handle", 0, 4)
	do(t, ctx, chromedp.Focus(chromedp.CSS(`#hypercase [data-handle="l"]`)), chromedp.KeyEvent(kb.End))
	at("End on the left handle", 3, 4)
	do(t, ctx, chromedp.KeyEvent(kb.Home))
	at("Home on the left handle", 0, 4)
	do(t, ctx, chromedp.KeyEvent(kb.ArrowRight))
	at("ArrowRight on the left handle", 1, 4)

	// A drag: the button goes down on the right handle, the pointer moves
	// to the track's third slot, and the button comes up there.
	down := func(p *input.DispatchMouseEventParams) { p.Buttons = 1 }
	x0, y0 := center(t, ctx, `#hypercase [data-handle="r"]`)
	x1, y1 := center(t, ctx, slot("r", 3))
	x2, y2 := center(t, ctx, slot("r", 2))
	do(t, ctx,
		chromedp.MouseEvent(input.DispatchMouseEventTypeMousePressed, x0, y0, chromedp.ButtonLeft, down, chromedp.ClickCount(1)),
		chromedp.MouseEvent(input.DispatchMouseEventTypeMouseMoved, x1, y1, chromedp.ButtonLeft, down),
		chromedp.MouseEvent(input.DispatchMouseEventTypeMouseMoved, x2, y2, chromedp.ButtonLeft, down),
		chromedp.MouseEvent(input.DispatchMouseEventTypeMouseReleased, x2, y2, chromedp.ButtonLeft, chromedp.ClickCount(1)),
	)
	at("a drag of the right handle to the third slot", 1, 2)
}

// TestNeighboursChanged: given a base, the modal's compass and arrow keys
// reach only the hypercases that changed: from a hypercase that didn't change, its
// buttons go to changed hypercases alone, and with one hypercase changed, that hypercase
// has none, each place saying no changed hypercase is there; and the keys
// say so.
func TestNeighboursChanged(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const archive = "step11/testdata/csv/prices.txtar"
	data := merged(t, g, archive)
	was := fmt.Sprintf("-- %s --\n4,6,10\n", calcStdout)
	if !strings.Contains(string(data), was) {
		t.Fatalf("%s has no %q, which the test changes", archive, was)
	}
	write(t, g, map[string]string{archive: strings.Replace(string(data), was, fmt.Sprintf("-- %s --\n4,6,11\n", calcStdout), 1)})
	page, m := serve(t, g, "HEAD")
	changed := hypercaseOf(t, rowOf(t, m, "csv/prices"), "calc")
	type compass struct {
		Go    []string `json:"go"`
		None  []string `json:"none"`
		Label string   `json:"label"`
		Keys  string   `json:"keys"`
	}
	const read = `({ go: [...document.querySelectorAll('#hypercase .compass button.go')].map(b => b.dataset.go), none: [...document.querySelectorAll('#hypercase .compass .go.none')].map(x => x.title), label: (document.querySelector('#hypercase .compass') || {}).ariaLabel || '', keys: (document.querySelector('#hypercase .keys') || {}).textContent || '' })`
	ctx := tab(t)
	do(t, ctx, load(link(page, changed.Address, "", "")))
	got := eval[compass](t, ctx, read)
	if len(got.Go) != 0 || len(got.None) != 4 || got.Label != "nearest changed hypercases" || !strings.Contains(got.Keys, "the nearest hypercases that changed") {
		t.Errorf("%s, the one hypercase that changed, has the compass %+v; want no buttons, four places with no changed hypercase, and keys that say so", changed.Address, got)
	}
	for _, title := range got.None {
		if !strings.HasPrefix(title, "no changed hypercase ") {
			t.Errorf("a place of %s's compass says %q, want that no changed hypercase is there", changed.Address, title)
		}
	}
	do(t, ctx, chromedp.Focus(chromedp.CSS(`#hypercase [data-close]`)), chromedp.KeyEvent(kb.ArrowDown))
	if got := shown(t, ctx); got.Address != changed.Address {
		t.Errorf("after ↓ from %s, the modal shows %s, want it still on %s", changed.Address, got.Address, changed.Address)
	}

	// csv/prices × evaluate didn't change, and its neighbours are the one
	// hypercase that did, wherever the model finds it.
	other := hypercaseOf(t, rowOf(t, m, "csv/prices"), "evaluate")
	var want []string
	for _, i := range []int{0, 2, 3, 1} {
		if n := other.Neighbours[i]; n != "" {
			want = append(want, n)
		}
	}
	if len(want) == 0 || slices.ContainsFunc(want, func(n string) bool { return n != changed.Address }) {
		t.Fatalf("the model gives %s the neighbours %q; the test needs %s among them, and only it", other.Address, other.Neighbours, changed.Address)
	}
	do(t, ctx, load(link(page, other.Address, "", "")))
	if got := eval[compass](t, ctx, read); !slices.Equal(got.Go, want) {
		t.Errorf("%s's compass goes to %q, want %q", other.Address, got.Go, want)
	}
}

// TestNeighbours: outside the panes, each arrow key opens the hypercase the
// model names the nearest that way, and does nothing where it names
// none; in a pane, an arrow key opens nothing; and the compass's buttons
// open the same hypercases, with no button where there is none.
func TestNeighbours(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	byAddress := map[string]view.Hypercase{}
	for _, co := range m.Corpora {
		for _, r := range co.Rows {
			for _, c := range r.Hypercases {
				byAddress[c.Address] = c
			}
		}
	}
	start := hypercaseOf(t, rowOf(t, m, "csv/prices"), "evaluate")
	ctx := tab(t)
	keys := []string{kb.ArrowUp, kb.ArrowDown, kb.ArrowLeft, kb.ArrowRight}
	names := []string{"ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"}
	for dir := range 4 {
		do(t, ctx, load(link(page, start.Address, "", "")),
			chromedp.Focus(chromedp.CSS(`#hypercase [data-close]`)), chromedp.KeyEvent(keys[dir]))
		want := start.Neighbours[dir]
		if want == "" {
			want = start.Address
		}
		if got := shown(t, ctx); !got.Open || got.Address != want {
			t.Errorf("%s on %s opens %q, want %q", names[dir], start.Address, got.Address, want)
		}
	}

	// From a hypercase with a neighbour each way the test goes, the keys chain.
	at := start
	for _, dir := range []int{2, 0, 1, 3} {
		next := at.Neighbours[dir]
		if next == "" {
			continue
		}
		do(t, ctx, chromedp.KeyEvent(keys[dir]))
		if got := shown(t, ctx); got.Address != next {
			t.Errorf("%s on %s opens %q, want %q", names[dir], at.Address, got.Address, next)
		}
		nc, ok := byAddress[next]
		if !ok {
			t.Fatalf("the model has no hypercase %s, which %s names its neighbour", next, at.Address)
		}
		at = nc
	}

	do(t, ctx, load(link(page, start.Address, "", "")),
		chromedp.Focus(chromedp.CSS(`#hypercase [data-pane="r"] summary`)), chromedp.KeyEvent(kb.ArrowDown))
	if got := shown(t, ctx); got.Address != start.Address {
		t.Errorf("ArrowDown in a pane opens %q, want it to open nothing", got.Address)
	}

	for dir := range 4 {
		do(t, ctx, load(link(page, start.Address, "", "")))
		sel := `#hypercase .compass .go.g` + strconv.Itoa(dir)
		tag := eval[string](t, ctx, `document.querySelector(`+jsString(sel)+`).tagName`)
		want := start.Neighbours[dir]
		if want == "" {
			if tag != "SPAN" {
				t.Errorf("the compass's %s is a %s, where %s has no hypercase that way, want no button", names[dir], tag, start.Address)
			}
			continue
		}
		do(t, ctx, chromedp.Click(chromedp.CSS(sel)))
		if got := shown(t, ctx); got.Address != want {
			t.Errorf("the compass's %s on %s opens %q, want %q", names[dir], start.Address, got.Address, want)
		}
	}
}

// hot reads what the panes mark as pointed at: on the left, each file's
// marked lines, or -1 where the whole file is marked; on the right, the
// marked files; and whether the panes say they're pointing.
type hot struct {
	Left     map[string][]int `json:"left"`
	Right    []int            `json:"right"`
	Pointing bool             `json:"pointing"`
}

const hotJS = `(() => {
  const left = {};
  for (const f of document.querySelectorAll('#hypercase [data-pane="l"] [data-lf]')) {
    const lines = [...f.querySelectorAll('.line.hot')].map(l => Number(l.dataset.n));
    if (f.classList.contains('hot')) lines.unshift(-1);
    if (lines.length) left[f.dataset.lf] = lines;
  }
  const right = [...document.querySelectorAll('#hypercase [data-pane="r"] [data-rf].hot')].map(f => Number(f.dataset.rf));
  const p = document.querySelector('#hypercase .panes');
  return { left, right, pointing: !!p && p.classList.contains('pointing') };
})()`

// TestPointing: pointing at a file on the right marks the lines, or the
// whole files, on the left that the model says it comes from; a click on
// a line on the left marks the files on the right that come from it, and
// keeps them marked while the pointer moves, until a second click.
func TestPointing(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	r := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, r, "calc")
	stages := stagesOf(t, c)
	// want is what pointing at a right file marks on the left, as the
	// model's sources give it.
	want := func(l string) map[string][]int {
		w := map[string][]int{}
		srcs := stageOf(t, r, stages[len(stages)-1]).Files[0].From[l]
		for _, s := range srcs {
			k := strconv.Itoa(s.File)
			if len(s.Lines) == 0 {
				w[k] = []int{-1}
				continue
			}
			for _, run := range s.Lines {
				for n := run[0]; n <= run[1]; n++ {
					w[k] = append(w[k], n)
				}
			}
		}
		return w
	}
	ctx := tab(t)
	right := `#hypercase [data-pane="r"] [data-rf="0"] > summary`

	// The input on the left, which the right's file comes from by lines,
	// its first among them.
	if w := want(stages[0]); len(w["0"]) == 0 || w["0"][0] != 1 {
		t.Fatalf("%s's last stage's file comes from %v of %s, and the test needs it to come from the first file's line 1", c.Address, w, stages[0])
	}
	do(t, ctx, load(link(page, c.Address, stages[0], "")))
	pointAt(t, ctx, right)
	got := eval[hot](t, ctx, hotJS)
	if w := want(stages[0]); !equalMarks(got.Left, w) || !slices.Equal(got.Right, []int{0}) || !got.Pointing {
		t.Errorf("pointing at the right's first file, with %s on the left, marks %+v, want %v on the left and the file itself", stages[0], got, w)
	}
	pointAt(t, ctx, `#hypercase .rail`)
	if got := eval[hot](t, ctx, hotJS); len(got.Left) != 0 || len(got.Right) != 0 || got.Pointing {
		t.Errorf("pointing at the rail, after the right's file, leaves %+v marked, want nothing", got)
	}

	// A click on a line on the left marks the right's files that come from
	// it, which stay marked while the pointer moves elsewhere.
	line := `#hypercase [data-pane="l"] [data-lf="0"] .line[data-n="1"]`
	do(t, ctx, chromedp.Click(chromedp.CSS(line)))
	got = eval[hot](t, ctx, hotJS)
	if !slices.Equal(got.Right, []int{0}) || !equalMarks(got.Left, map[string][]int{"0": {1}}) {
		t.Errorf("a click on the left's line 1 marks %+v, want that line and the right's file that comes from it", got)
	}
	pointAt(t, ctx, `#hypercase .rail`)
	if again := eval[hot](t, ctx, hotJS); !slices.Equal(again.Right, got.Right) || !equalMarks(again.Left, got.Left) {
		t.Errorf("after the click, pointing elsewhere changes the marks to %+v, want them kept", again)
	}
	do(t, ctx, chromedp.Click(chromedp.CSS(line)))
	if got := eval[hot](t, ctx, hotJS); len(got.Left) != 0 || len(got.Right) != 0 {
		t.Errorf("a second click on the line leaves %+v marked, want nothing", got)
	}

	// With the morphism's product on the left, the right's file comes from
	// its files whole.
	do(t, ctx, load(link(page, c.Address, "", "")))
	pointAt(t, ctx, right)
	got = eval[hot](t, ctx, hotJS)
	if w := want(stages[len(stages)-2]); !equalMarks(got.Left, w) {
		t.Errorf("pointing at the right's first file, with %s on the left, marks %v on the left, want %v", stages[len(stages)-2], got.Left, w)
	}
}

// equalMarks reports whether two files' marks are the same.
func equalMarks(a, b map[string][]int) bool {
	if len(a) != len(b) {
		return false
	}
	for k, x := range a {
		if !slices.Equal(x, b[k]) {
			return false
		}
	}
	return true
}

// TestPointingScrolls: pointing at a file on the right scrolls the left
// pane, and only the left pane, to the first of its sources there, so
// what is under the pointer stays: in a window wide enough for the panes
// to stand side by side, the source comes into sight; in one so narrow
// they stack, and scroll as one, nothing scrolls, and the marks stay.
func TestPointingScrolls(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	r := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, r, "format")
	stages := stagesOf(t, c)
	srcs := stageOf(t, r, stages[len(stages)-1]).Files[0].From[stages[1]]
	if len(srcs) != 1 || srcs[0].File == 0 || len(srcs[0].Lines) != 0 {
		t.Fatalf("%s's last stage's file comes from %+v of %s, and the test needs one whole file there, not the first", c.Address, srcs, stages[1])
	}
	lf := strconv.Itoa(srcs[0].File)
	right := `#hypercase [data-pane="r"] [data-rf="0"] > summary`
	inSight := `(() => { const p = document.querySelector('#hypercase [data-pane="l"]'), a = p.querySelector('[data-lf="` + lf + `"]').getBoundingClientRect(), b = p.getBoundingClientRect(); return a.top < b.bottom && a.bottom > b.top; })()`
	scrolled := `(() => { let n = 0; for (const e of document.querySelectorAll('#hypercase, #hypercase *')) n += e.scrollTop; return n; })()`
	for _, size := range []struct {
		w, h    int64
		stacked bool
	}{{1400, 420, false}, {800, 420, true}} {
		ctx := tabSized(t, size.w, size.h)
		do(t, ctx, load(link(page, c.Address, stages[1], "")))
		if !size.stacked && eval[bool](t, ctx, inSight) {
			t.Fatalf("in a %dx%d window, the left's file %s is in sight before any pointing, and the test needs it out of sight", size.w, size.h, lf)
		}
		x, y := center(t, ctx, right)
		before := eval[float64](t, ctx, scrolled)
		do(t, ctx, chromedp.MouseEvent(input.DispatchMouseEventTypeMouseMoved, x, y))
		got := eval[hot](t, ctx, hotJS)
		if !equalMarks(got.Left, map[string][]int{lf: {-1}}) || !slices.Equal(got.Right, []int{0}) {
			t.Errorf("in a %dx%d window, pointing at the right's file marks %+v, want the left's file %s whole and the right's file", size.w, size.h, got, lf)
		}
		switch {
		case !size.stacked && !eval[bool](t, ctx, inSight):
			t.Errorf("in a %dx%d window, pointing at the right's file leaves its source on the left out of sight", size.w, size.h)
		case size.stacked && eval[float64](t, ctx, scrolled) != before:
			t.Errorf("in a %dx%d window, where the panes stack, pointing at the right's file scrolls the modal", size.w, size.h)
		}
	}
}

// marked is one file of a pane as the page shows it: its path, the class
// that shades its name with its diff, its lines the diff added, by
// number, and the lines it lacks that the diff shows, by text.
type marked struct {
	Path    string   `json:"path"`
	Class   string   `json:"class"`
	Added   []int    `json:"added"`
	Removed []string `json:"removed"`
	// Description is the line under its name that describes it.
	Description string `json:"description"`
}

// paneJS reads a pane's files, by its side.
func paneJS(side string) string {
	return `[...document.querySelectorAll('#hypercase [data-pane="` + side + `"] > details.sf:not(.gone)')].map(d => {
  const code = d.querySelector(':scope > summary > code'), desc = d.querySelector(':scope > summary > .sdesc');
  return {
    path: code.textContent, class: code.className,
    added: [...d.querySelectorAll('.line.d-add')].map(l => Number(l.dataset.n)),
    removed: [...d.querySelectorAll('.line.rm .cl')].map(l => l.textContent.replace(/\n$/, '')),
    description: desc ? desc.textContent : '',
  };
})`
}

// wantMarks is what a pane shows of a stage's files under a diff: for
// each file, the class of its diff's kind and the diff's lines, where
// diffOf gives it one.
func wantMarks(files []view.StageFile, diffOf func(view.StageFile) *view.FileDiff) []marked {
	var w []marked
	for _, f := range files {
		m := marked{Path: f.Path, Added: []int{}, Removed: []string{}, Description: text(f.Description)}
		if d := diffOf(f); d != nil {
			m.Class = map[string]string{"added": "dl-add", "removed": "dl-del"}[d.How]
			if m.Class == "" {
				m.Class = "dl-chg"
			}
			for _, run := range d.Diff.Added {
				for n := run[0]; n <= run[1]; n++ {
					m.Added = append(m.Added, n)
				}
			}
			for _, r := range d.Diff.Removed {
				m.Removed = append(m.Removed, r.Lines...)
			}
		}
		w = append(w, m)
	}
	return w
}

// text is a model's text, as a page shows it.
func text(x view.Text) string {
	var b strings.Builder
	for _, s := range x {
		b.WriteString(s.Text)
	}
	return b.String()
}

// stageOf is a row's stage by its ID.
func stageOf(t *testing.T, r view.Row, id string) view.Stage {
	t.Helper()
	for _, s := range r.Stages {
		if s.ID == id {
			return s
		}
	}
	t.Fatalf("%s has no stage %s", r.Input, id)
	return view.Stage{}
}

// equalPanes reports whether a pane shows what is wanted of it.
func equalPanes(got, want []marked) bool {
	return slices.EqualFunc(got, want, func(a, b marked) bool {
		return a.Path == b.Path && a.Class == b.Class && slices.Equal(a.Added, b.Added) && slices.Equal(a.Removed, b.Removed) && a.Description == b.Description
	})
}

// TestDiffSinceBefore: given a base, the modal's panes show, at first,
// each file's diff since the base: its name shaded by how it changed, its
// added lines marked, and the lines it lost shown where they were; the
// other diff the toolbar offers, none, shows no marks.
func TestDiffSinceBefore(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const archive = "step11/testdata/csv/prices.txtar"
	data := merged(t, g, archive)
	was := fmt.Sprintf("-- %s --\n4,6,10\n", calcStdout)
	if !strings.Contains(string(data), was) {
		t.Fatalf("%s has no %q, which the test changes", archive, was)
	}
	write(t, g, map[string]string{archive: strings.Replace(string(data), was, fmt.Sprintf("-- %s --\n4,6,11\nsum\n", calcStdout), 1)})
	page, m := serve(t, g, "HEAD")
	r := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, r, "calc")
	stages := stagesOf(t, c)
	right := stageOf(t, r, stages[len(stages)-1])
	if right.Files[0].Since == nil {
		t.Fatalf("the model gives %s's %s no diff since the base", c.Address, right.Files[0].Path)
	}
	ctx := tab(t)
	do(t, ctx, load(link(page, c.Address, "", "")))
	if got := shown(t, ctx); !slices.Equal(got.Modes, []string{"since", "none"}) || got.Mode != "since" {
		t.Errorf("the toolbar offers %q, showing %q, want since and none, showing since", got.Modes, got.Mode)
	}
	since := func(f view.StageFile) *view.FileDiff { return f.Since }
	if got, want := eval[[]marked](t, ctx, paneJS("r")), wantMarks(right.Files, since); !equalPanes(got, want) {
		t.Errorf("under since, the right pane shows %+v, want %+v", got, want)
	}
	left := stageOf(t, r, stages[len(stages)-2])
	if got, want := eval[[]marked](t, ctx, paneJS("l")), wantMarks(left.Files, since); !equalPanes(got, want) {
		t.Errorf("under since, the left pane shows %+v, want %+v", got, want)
	}
	do(t, ctx, chromedp.Click(chromedp.CSS(`#hypercase [data-set="dm"][data-v="none"]`)))
	none := func(view.StageFile) *view.FileDiff { return nil }
	if got, want := eval[[]marked](t, ctx, paneJS("r")), wantMarks(right.Files, none); !equalPanes(got, want) {
		t.Errorf("under none, the right pane shows %+v, want %+v", got, want)
	}
	if got := shown(t, ctx); got.Mode != "none" || got.Dm != "none" {
		t.Errorf("after a click on none, the toolbar shows %q and the hash keeps %q, want none", got.Mode, got.Dm)
	}
}

// TestInputViews: a base's input view, opened from its variant's row,
// shows its input in one pane, with no diff to pick; a variant's, opened
// the same way, shows the base's input on the left and the variant's on
// the right, and, its layout the same, offers the diff left → right and
// shows it first, marking each file of the right that differs from the
// left's path; a diff the reader picks stays from hypercase to hypercase; and a
// hypercase whose right stage has another layout from its left's offers no
// left → right.
func TestInputViews(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	base := rowOf(t, m, "sheet/twice")
	variant := rowOf(t, m, "sheet/twice/variant/cycle")
	ctx := tab(t)
	vo, _ := json.Marshal(base.Archive)
	do(t, ctx, load(page),
		chromedp.Click(chromedp.CSS(`#matrix [data-act="vo"][data-k='`+string(vo)+`']`)),
		chromedp.Click(chromedp.CSS(`#matrix `+opener(base.Archive, base.Input, ""))))
	got := shown(t, ctx)
	if !got.Open || got.Address != base.Input || len(got.Panes) != 1 || !slices.Equal(got.Panes[0], filesOf(t, base, "in")) {
		t.Errorf("the base's input view shows %+v, want its input's files in one pane", got)
	}
	if one := eval[bool](t, ctx, `!!document.querySelector('#hypercase .panes.one')`); !one {
		t.Errorf("the base's input view's panes aren't one")
	}
	if !slices.Equal(got.Modes, []string{"none"}) {
		t.Errorf("the base's input view offers the diffs %q, want none alone", got.Modes)
	}

	do(t, ctx, chromedp.Click(chromedp.CSS(`[data-close]`)),
		chromedp.Click(chromedp.CSS(`#matrix `+opener(variant.Archive, variant.Input, ""))))
	got = shown(t, ctx)
	prefix := strings.TrimSuffix(variant.Prefix, "/")
	if !got.Open || got.Address != variant.Input || len(got.Panes) != 2 {
		t.Fatalf("the variant's input view shows %+v, want two panes", got)
	}
	if !slices.Equal(got.Modes, []string{"lr", "none"}) || got.Mode != "lr" {
		t.Errorf("the variant's input view offers %q, showing %q, want left → right and none, showing left → right", got.Modes, got.Mode)
	}
	right := stageOf(t, variant, prefix)
	var same *view.StageDiff
	for i := range right.Same {
		if right.Same[i].Stage == "in" {
			same = &right.Same[i]
		}
	}
	if same == nil {
		t.Fatalf("the model gives %s no diff from the input", prefix)
	}
	lr := func(f view.StageFile) *view.FileDiff {
		for i := range same.Files {
			if same.Files[i].Path == f.Path {
				return &same.Files[i]
			}
		}
		return nil
	}
	if got, want := eval[[]marked](t, ctx, paneJS("r")), wantMarks(right.Files, lr); !equalPanes(got, want) {
		t.Errorf("under left → right, the right pane shows %+v, want %+v", got, want)
	}

	// The diff a reader picks stays for the next hypercase that offers it,
	// and one a hypercase falls back to, as the base's input view does to none,
	// doesn't.
	do(t, ctx, chromedp.Click(chromedp.CSS(`#hypercase [data-set="dm"][data-v="none"]`)),
		chromedp.Click(chromedp.CSS(`[data-close]`)),
		chromedp.Click(chromedp.CSS(`#matrix `+opener(base.Archive, base.Input, ""))),
		chromedp.Click(chromedp.CSS(`[data-close]`)),
		chromedp.Click(chromedp.CSS(`#matrix `+opener(variant.Archive, variant.Input, ""))))
	if got := shown(t, ctx); got.Mode != "none" {
		t.Errorf("after the reader picks none, the variant's input view, opened again, shows %q, want none", got.Mode)
	}

	prices := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, prices, "calc")
	stages := stagesOf(t, c)
	if len(stageOf(t, prices, stages[len(stages)-1]).Same) != 0 {
		t.Fatalf("%s's last stage has the layout of a stage before it, and the test needs one that hasn't", c.Address)
	}
	do(t, ctx, load(link(page, c.Address, "", "")))
	if got := shown(t, ctx); slices.Contains(got.Modes, "lr") {
		t.Errorf("%s, whose right stage's layout is another than its left's, offers the diffs %q, want no left → right", c.Address, got.Modes)
	}
}

// TestDescriptions: under each file's name in a pane, a line gives the
// description the model gives it, from its output declaration; an input's
// file, which no declaration describes, has none.
func TestDescriptions(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	r := rowOf(t, m, "csv/prices")
	c := hypercaseOf(t, r, "evaluate")
	stages := stagesOf(t, c)
	ctx := tab(t)
	described := 0
	for _, pair := range [][2]string{{stages[len(stages)-2], stages[len(stages)-1]}, {stages[0], stages[1]}} {
		do(t, ctx, load(link(page, c.Address, pair[0], pair[1])))
		for i, side := range []string{"l", "r"} {
			s := stageOf(t, r, pair[i])
			got := eval[[]marked](t, ctx, paneJS(side))
			if len(got) != len(s.Files) {
				t.Fatalf("the pane of %s shows %d files, want %d", s.ID, len(got), len(s.Files))
			}
			for j, f := range s.Files {
				if want := text(f.Description); got[j].Description != want {
					t.Errorf("%s's %s has the description %q, want %q", s.ID, f.Path, got[j].Description, want)
				}
				if len(f.Description) > 0 {
					described++
				}
			}
		}
	}
	if described == 0 {
		t.Errorf("no file the test shows has a description, and the test needs some")
	}
	if len(stageOf(t, r, stages[0]).Files[0].Description) != 0 {
		t.Errorf("the model describes the input's file, which the test needs undescribed")
	}
}

// TestGoneHypercase: given a base, a hypercase only the base has, of a variant the
// head no longer has, opens in the modal with its outcome before, no hypercase
// after, and its files' diffs from the base. It has no rail and no panes,
// which #120 asks for.
func TestGoneHypercase(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const archive = "step11/testdata/sheet/twice.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	a := txtar.Parse(data)
	n := len(a.Files)
	a.Files = slices.DeleteFunc(a.Files, func(f txtar.File) bool { return strings.HasPrefix(f.Name, "variant/cycle/") })
	if len(a.Files) == n {
		t.Fatalf("%s has no variant cycle, which the test removes", archive)
	}
	g.Write(map[string]string{archive: string(txtar.Format(a))})
	page, _ := serve(t, g, "HEAD")
	ctx := tab(t)
	cycle := address("sheet/twice/variant/cycle", "parse")
	do(t, ctx, load(link(page, cycle, "", "")))
	if got := shown(t, ctx); !got.Open || got.Address != cycle || len(got.Panes) != 0 || got.At != [2]int{-1, -1} {
		t.Errorf("the hypercase only the base has opens %+v, want the modal open on %s, with no rail and no panes", got, cycle)
	}
	type gone struct {
		Outcome string `json:"outcome"`
		Diffs   int    `json:"diffs"`
	}
	got := eval[gone](t, ctx, `(() => {
  const d = [...document.querySelectorAll('#hypercase .dim')].find(x => x.querySelector('.lab').textContent === 'outcome');
  return { outcome: d ? d.querySelector('.val').textContent : '', diffs: document.querySelectorAll('#hypercase .gonebody details.fdiff').length };
})()`)
	if !strings.HasSuffix(got.Outcome, "before; after, no hypercase") || got.Diffs == 0 {
		t.Errorf("the hypercase only the base has shows the outcome %q and %d files' diffs, want its outcome before, no hypercase after, and its files' diffs", got.Outcome, got.Diffs)
	}
}

// TestClosedGap: a hypercase a gap marks whose test passed is a gap
// that is closed, which the run fails: its matrix entry is marked failed,
// and its modal says why.
func TestClosedGap(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const archive = "step11/testdata/csv/prices.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	a := txtar.Parse(data)
	if slices.ContainsFunc(a.Files, func(f txtar.File) bool { return f.Name == "gaps" }) {
		t.Fatalf("%s has a gaps section, and the test adds one", archive)
	}
	a.Files = append(a.Files, txtar.File{Name: "gaps", Data: []byte(fmt.Sprintf("%s calc should fail here\n", goTest("calc")))})
	g.Write(map[string]string{archive: string(txtar.Format(a))})
	page, m := serve(t, g, "")
	r := rowOf(t, m, "csv/prices")
	if c := hypercaseOf(t, r, "calc"); c.State != "passed" {
		t.Fatalf("%s's outcome says %s, and the test needs passed", c.Address, c.State)
	}
	ctx := tab(t)
	do(t, ctx, load(page))
	if cls := eval[string](t, ctx, `document.querySelector(`+jsString(entry(r.Archive, "calc"))+`).className`); !strings.Contains(" "+cls+" ", " m-failed ") {
		t.Errorf("the entry of csv/prices × calc has the classes %q, want it marked failed", cls)
	}
	do(t, ctx, chromedp.Click(chromedp.CSS(entry(r.Archive, "calc"))))
	outcome := eval[string](t, ctx, `(() => { const d = [...document.querySelectorAll('#hypercase .dim')].find(x => x.querySelector('.lab').textContent === 'outcome'); return d ? d.querySelector('.val').textContent : ''; })()`)
	if !strings.HasSuffix(outcome, "its test passed, so its gap is closed, and the run fails it until the gap is removed") {
		t.Errorf("the hypercase's outcome reads %q, want it to say its test passed, so its gap is closed, and the run fails it until the gap is removed", outcome)
	}
}

// todoHypercase is the model's to-do hypercase of an address, in a list of a kind,
// or in any list for "".
func todoHypercase(t *testing.T, m *view.Model, kind, address string) view.TodoHypercase {
	t.Helper()
	for _, l := range m.Todo.Lists {
		if kind != "" && l.Kind != kind {
			continue
		}
		for _, g := range l.Groups {
			for _, c := range g.Hypercases {
				if c.Address == address {
					return c
				}
			}
		}
	}
	t.Fatalf("the model's to-do list %s has no hypercase %s", kind, address)
	return view.TodoHypercase{}
}

// todoLine is a selector for a to-do hypercase's line's button, which opens it.
func todoLine(address string) string {
	return `#todo button.name[data-todo=` + jsString(address) + `]`
}

// TestTodoOpens: the page opens on the matrix, the to-do view hidden, and
// the view's switch shows the to-do view, which the hash keeps; a click
// on a hypercase's line opens it in the modal, at the handles the model gives
// it, which the hash keeps; Escape closes it and gives the focus back to
// the line; and the switch shows the matrix again, which the hash keeps
// by naming no view.
func TestTodoOpens(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const archive = "step11/testdata/csv/prices.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	a := txtar.Parse(data)
	a.Files = append(a.Files, txtar.File{Name: "gaps", Data: []byte(fmt.Sprintf("%s calc should fail here\n", goTest("calc")))})
	g.Write(map[string]string{archive: string(txtar.Format(a))})
	page, m := serve(t, g, "")
	c := todoHypercase(t, m, view.TodoClosed, address("csv/prices", "calc"))
	ctx := tab(t)
	do(t, ctx, load(page))
	type panes struct {
		Todo   bool `json:"todo"`
		Matrix bool `json:"matrix"`
	}
	const visible = `({ todo: document.getElementById('todo-pane').offsetParent !== null, matrix: document.getElementById('matrix-pane').offsetParent !== null })`
	const view = `new URLSearchParams(location.hash.slice(1)).get('view') || ''`
	if got := eval[panes](t, ctx, visible); got.Todo || !got.Matrix {
		t.Errorf("as the page opens, the to-do view shows: %v, the matrix: %v; want the matrix alone", got.Todo, got.Matrix)
	}
	do(t, ctx, chromedp.Click(chromedp.CSS(`[data-set="view"][data-v="todo"]`)))
	if got := eval[panes](t, ctx, visible); !got.Todo || got.Matrix {
		t.Errorf("after the switch, the to-do view shows: %v, the matrix: %v; want the to-do view alone", got.Todo, got.Matrix)
	}
	if h := eval[string](t, ctx, view); h != "todo" {
		t.Errorf("after the switch, the hash's view is %q, want todo", h)
	}
	do(t, ctx, chromedp.Click(chromedp.CSS(todoLine(c.Address))))
	got := shown(t, ctx)
	if !got.Open || got.Address != c.Address || got.L != c.L || got.R != c.R {
		t.Fatalf("after a click on its line, the modal shows %+v, want it open on %s at l=%s and r=%s", got, c.Address, c.L, c.R)
	}
	do(t, ctx, chromedp.KeyEvent(kb.Escape))
	if !until(t, ctx, `!document.getElementById('hypercase').open && document.activeElement && document.activeElement.matches(`+jsString(todoLine(c.Address))+`)`) {
		t.Errorf("after Escape, the modal shows %+v and the focus is on %q, want it closed and the focus on the hypercase's line", shown(t, ctx), eval[string](t, ctx, `document.activeElement ? document.activeElement.outerHTML.slice(0, 120) : ''`))
	}
	do(t, ctx, chromedp.Click(chromedp.CSS(`[data-set="view"][data-v="matrix"]`)))
	if got := eval[panes](t, ctx, visible); got.Todo || !got.Matrix {
		t.Errorf("after the switch, the to-do view shows: %v, the matrix: %v; want the matrix alone", got.Todo, got.Matrix)
	}
	if h := eval[string](t, ctx, view); h != "" {
		t.Errorf("after the switch back, the hash's view is %q, want none", h)
	}
}

// TestTodoApproveHandles: given a base, a hypercase to approve opens with its
// left pane on what its test received and its right on its output, as
// the model gives them: a file morphism whose product changed opens on
// its input and on its one stage, which has its product.
func TestTodoApproveHandles(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const archive = "step11/testdata/csv/prices.txtar"
	a := txtar.Parse(merged(t, g, archive))
	i := slices.IndexFunc(a.Files, func(f txtar.File) bool { return f.Name == importA1 })
	if i < 0 {
		t.Fatalf("%s has no %s, which the test changes", archive, importA1)
	}
	a.Files[i].Data = append(a.Files[i].Data, "2\n"...)
	write(t, g, map[string]string{archive: string(txtar.Format(a))})
	page, m := serve(t, g, "HEAD")
	c := todoHypercase(t, m, view.TodoApprove, address("csv/prices", "import"))
	stages := stagesOf(t, hypercaseOf(t, rowOf(t, m, "csv/prices"), "import"))
	if c.L != stages[0] || c.R != outStage("import") {
		t.Fatalf("the model opens csv/prices × import at %s and %s, of %v; the test needs its input and its morphism's stage", c.L, c.R, stages)
	}
	ctx := tab(t)
	do(t, ctx, load(todo(page)), chromedp.Click(chromedp.CSS(todoLine(c.Address))))
	got := shown(t, ctx)
	if !got.Open || got.Address != c.Address || got.At != [2]int{slices.Index(stages, c.L), slices.Index(stages, c.R)} {
		t.Errorf("csv/prices × import opens %+v, want its handles at %s and %s, of %v", got, c.L, c.R, stages)
	}
}

// TestTodoArrows: in the to-do view, the modal's ↓ and ↑ open the to-do
// hypercases after and before its hypercase, as the model orders them, each at its
// handles, and ← and → open nothing; its compass has those two buttons.
func TestTodoArrows(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	var first view.TodoHypercase
	for _, l := range m.Todo.Lists {
		for _, g := range l.Groups {
			for _, c := range g.Hypercases {
				if c.Address != "" && c.Prev == "" {
					first = c
				}
			}
		}
	}
	if first.Next == "" {
		t.Fatalf("the toy's to-do lists have no two hypercases, which the test needs: %+v", m.Todo)
	}
	next := todoHypercase(t, m, "", first.Next)
	ctx := tab(t)
	u := todo(page) + "&hypercase=" + url.QueryEscape(first.Address) + "&l=" + url.QueryEscape(first.L) + "&r=" + url.QueryEscape(first.R)
	do(t, ctx, load(u))
	if n := eval[int](t, ctx, `document.querySelectorAll('#hypercase .compass .go').length`); n != 2 {
		t.Errorf("the compass has %d buttons, want 2, before and after", n)
	}
	do(t, ctx, chromedp.Focus(chromedp.CSS(`#hypercase`)), chromedp.KeyEvent(kb.ArrowLeft))
	if got := shown(t, ctx); got.Address != first.Address {
		t.Errorf("after ←, the modal shows %s, want %s still", got.Address, first.Address)
	}
	do(t, ctx, chromedp.KeyEvent(kb.ArrowDown))
	if got := shown(t, ctx); got.Address != next.Address || got.L != next.L || got.R != next.R {
		t.Errorf("after ↓, the modal shows %+v, want %s at l=%s and r=%s", got, next.Address, next.L, next.R)
	}
	do(t, ctx, chromedp.KeyEvent(kb.ArrowUp))
	if got := shown(t, ctx); got.Address != first.Address {
		t.Errorf("after ↑, the modal shows %s, want %s", got.Address, first.Address)
	}
}

// TestTodoUnplaced: given a base, the report's changed hypercases that
// the matrix doesn't show are a list of the to-do view, each line its
// input, its test, its rank and its files, so a change that only they
// have doesn't read as nothing to do.
func TestTodoUnplaced(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	m, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(g.Dir, "step11"), Env: gittest.Env(), Base: "HEAD"})
	if err != nil {
		t.Fatal(err)
	}
	if len(m.Changes.Cases) != 0 {
		t.Fatalf("the toy changed in %d hypercases since HEAD, and the test needs none", len(m.Changes.Cases))
	}
	m.Changes.Unplaced = []view.HypercaseChange{{Input: "sheet/ghost", Test: goTest("calc"), Rank: view.KindBytes, Files: []view.FileChange{{Path: "stdout.txt", How: "changed"}}}}
	m.AddTodo()
	ctx := tab(t)
	do(t, ctx, load(todo(servePage(t, m))))
	type list struct {
		Lines []string `json:"lines"`
		None  bool     `json:"none"`
	}
	got := eval[list](t, ctx, `({ lines: [...document.querySelectorAll('#tl-unplaced .it')].map(e => [...e.children].map(c => c.textContent.trim()).filter(x => x).join(' | ')), none: !!document.querySelector('#todo .tnone') })`)
	if want := []string{fmt.Sprintf("sheet/ghost | %s | bytes changed stdout.txt", goTest("calc"))}; got.None || !slices.Equal(got.Lines, want) {
		t.Errorf("the to-do view says nothing to do: %v, and lists the changed hypercases the matrix doesn't show as %q; want %q", got.None, got.Lines, want)
	}
}

// TestTodoMatrixState: the to-do view reads none of the matrix's state
// in the hash, so a popover the matrix's layout draws throws nothing
// where there is no matrix.
func TestTodoMatrixState(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	state, _ := json.Marshal(map[string]any{"pop": []string{"drill", rowOf(t, m, "csv/prices").Archive, goTest("calc")}})
	ctx := tab(t)
	do(t, ctx, load(todo(page)+"&m="+url.QueryEscape(string(state))))
	if !eval[bool](t, ctx, `document.getElementById('todo-pane').offsetParent !== null`) {
		t.Errorf("with the matrix's state in the hash, the page doesn't show the to-do view")
	}
}

// TestTodoIssueLinks: an issue the to-do view names links only where its
// URL is a web page's, as the page's other links do, so a gap's
// link to anything else shows as its text.
func TestTodoIssueLinks(t *testing.T) {
	t.Parallel()
	g := toy(t)
	m, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(g.Dir, "step11"), Env: gittest.Env()})
	if err != nil {
		t.Fatal(err)
	}
	var issue *view.Segment
	for _, l := range m.Todo.Lists {
		if l.Kind == view.TodoGaps && len(l.Groups) > 0 && l.Groups[0].Issue != nil {
			issue = l.Groups[0].Issue
		}
	}
	if issue == nil {
		t.Fatalf("the toy's known gaps name no issue, and the test needs one")
	}
	issue.URL = "javascript:alert(1)"
	ctx := tab(t)
	do(t, ctx, load(todo(servePage(t, m))))
	type links struct {
		Bad  int  `json:"bad"`
		Text bool `json:"text"`
	}
	got := eval[links](t, ctx, `({ bad: [...document.querySelectorAll('#todo a')].filter(a => !/^https?:/i.test(a.getAttribute('href') || '')).length, text: [...document.querySelectorAll('#tl-gaps .tgh')].some(h => h.textContent.includes(`+jsString(issue.Text)+`)) })`)
	if got.Bad != 0 || !got.Text {
		t.Errorf("the to-do view has %d links to other than a web page, and names the issue %s: %v; want none, and its name", got.Bad, issue.Text, got.Text)
	}
}

// TestTodoCompassOutsideLists: in the to-do view, a hypercase of no list, as a
// link opens, has the matrix's four nearest hypercases in its compass, which
// the arrow keys open, rather than the lists' two.
func TestTodoCompassOutsideLists(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	listed := map[string]bool{}
	for _, l := range m.Todo.Lists {
		for _, g := range l.Groups {
			for _, c := range g.Hypercases {
				listed[c.Address] = true
			}
		}
	}
	var hc view.Hypercase
	for _, cp := range m.Corpora {
		for _, r := range cp.Rows {
			for _, c := range r.Hypercases {
				if hc.Address == "" && c.Present && c.Address != "" && !listed[c.Address] && c.Neighbours[3] != "" {
					hc = c
				}
			}
		}
	}
	if hc.Address == "" {
		t.Fatalf("the toy has no hypercase outside the to-do lists with a hypercase after it, and the test needs one")
	}
	ctx := tab(t)
	do(t, ctx, load(todo(page)+"&hypercase="+url.QueryEscape(hc.Address)))
	var want []string
	for _, i := range []int{0, 2, 3, 1} {
		if hc.Neighbours[i] != "" {
			want = append(want, hc.Neighbours[i])
		}
	}
	if got := eval[[]string](t, ctx, `[...document.querySelectorAll('#hypercase .compass:not(.todo) button.go')].map(b => b.dataset.go)`); !slices.Equal(got, want) {
		t.Errorf("%s's compass in the to-do view goes to %q, want its nearest hypercases %q", hc.Address, got, want)
	}
	do(t, ctx, chromedp.KeyEvent(kb.ArrowRight))
	if got := shown(t, ctx); got.Address != hc.Neighbours[3] {
		t.Errorf("after →, the modal shows %s, want %s", got.Address, hc.Neighbours[3])
	}
}

// TestTodoGoneHypercase: given a base, a hypercase to approve that only the base
// has, as a variant removed, opens with the lists' compass and keys, and
// ↓ opens the hypercase after it in the lists.
func TestTodoGoneHypercase(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const archive = "step11/testdata/sheet/twice.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	a := txtar.Parse(data)
	a.Files = slices.DeleteFunc(a.Files, func(f txtar.File) bool { return strings.HasPrefix(f.Name, "variant/cycle/") })
	g.Write(map[string]string{archive: string(txtar.Format(a))})
	page, m := serve(t, g, "HEAD")
	c := todoHypercase(t, m, view.TodoApprove, address("sheet/twice/variant/cycle", "parse"))
	if c.Next == "" {
		t.Fatalf("%s has no hypercase after it in the lists, and the test needs one", c.Address)
	}
	ctx := tab(t)
	do(t, ctx, load(todo(page)), chromedp.Click(chromedp.CSS(todoLine(c.Address))))
	type compass struct {
		Go   []string `json:"go"`
		Keys string   `json:"keys"`
	}
	got := eval[compass](t, ctx, `({ go: [...document.querySelectorAll('#hypercase .compass.todo button.go')].map(b => b.dataset.go), keys: (document.querySelector('#hypercase .keys') || {}).textContent || '' })`)
	var want []string
	for _, x := range []string{c.Prev, c.Next} {
		if x != "" {
			want = append(want, x)
		}
	}
	if !slices.Equal(got.Go, want) || !strings.Contains(got.Keys, "before and after it to do") {
		t.Errorf("%s, which only the base has, has a compass to %q and keys %q; want the lists' compass to %q and their keys", c.Address, got.Go, got.Keys, want)
	}
	do(t, ctx, chromedp.KeyEvent(kb.ArrowDown))
	if got := shown(t, ctx); got.Address != c.Next {
		t.Errorf("after ↓, the modal shows %s, want %s", got.Address, c.Next)
	}
}

// TestTodoLinkHandles: in the to-do view, a link to a hypercase of the lists
// that names no handles opens it at the handles its line opens it at; and,
// closed, a hypercase of no list gives the focus to the first line, not to
// nothing.
func TestTodoLinkHandles(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const archive = "step11/testdata/csv/prices.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	a := txtar.Parse(data)
	a.Files = append(a.Files, txtar.File{Name: "gaps", Data: []byte(fmt.Sprintf("%s import should fail here\n", goTest("import")))})
	g.Write(map[string]string{archive: string(txtar.Format(a))})
	page, m := serve(t, g, "")
	c := todoHypercase(t, m, view.TodoClosed, address("csv/prices", "import"))
	stages := stagesOf(t, hypercaseOf(t, rowOf(t, m, "csv/prices"), "import"))
	at := [2]int{slices.Index(stages, c.L), slices.Index(stages, c.R)}
	ctx := tab(t)
	do(t, ctx, load(todo(page)+"&hypercase="+url.QueryEscape(c.Address)))
	if got := shown(t, ctx); !got.Open || got.Address != c.Address || got.At != at {
		t.Errorf("a link to %s opens %+v, want its handles at %s and %s, of %v", c.Address, got, c.L, c.R, stages)
	}

	// csv/prices × calc passed, and no gap marks it.
	other := hypercaseOf(t, rowOf(t, m, "csv/prices"), "calc")
	do(t, ctx, load(todo(page)+"&hypercase="+url.QueryEscape(other.Address)))
	if got := shown(t, ctx); !got.Open || got.Address != other.Address {
		t.Fatalf("a link to %s opens %+v, want the modal open on it", other.Address, got)
	}
	do(t, ctx, chromedp.KeyEvent(kb.Escape))
	if !until(t, ctx, `!document.getElementById('hypercase').open && document.activeElement && document.activeElement.matches('#todo button[data-todo]')`) {
		t.Errorf("after Escape on %s, a hypercase of no list, the modal shows %+v and the focus is on %q, want it closed and the focus on a line of the lists", other.Address, shown(t, ctx), eval[string](t, ctx, `document.activeElement ? document.activeElement.outerHTML.slice(0, 120) : ''`))
	}
}

// TestFlawWords: the row header of each of an input's variants gives
// the flaws the variant states in a stated-flaws wrapper, titled with
// them; the input's popover's variants table gives each variant's flaws
// under states; and a hypercase's reads entry names the flaws its input states
// that its test read, or says it read none of them. An input's own row
// header gives none, though the report gives an input's flaws beside it:
// so an input of one variant, which has no variant rows, shows its flaws
// only in its popover, which #124 records.
func TestFlawWords(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	ctx := tab(t)
	do(t, ctx, load(page))

	// sheet/loop's variants, opened, each give the flaws the model says
	// it states. Every other input's rows are closed, or it has one
	// variant, so its row headers are its input's, which give none.
	loop := rowOf(t, m, "sheet/loop")
	var want [][2]string
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			if r.Archive != loop.Archive || len(r.Flaws) == 0 {
				continue
			}
			var names []string
			for _, f := range r.Flaws {
				names = append(names, f.Name)
			}
			want = append(want, [2]string{"the flaws it states: " + strings.Join(names, ", "), strings.Join(names, ", ")})
		}
	}
	if len(want) < 2 {
		t.Fatalf("sheet/loop has %d variants that state flaws, and the test needs two or more", len(want))
	}
	k, _ := json.Marshal(loop.Archive)
	do(t, ctx, chromedp.Click(chromedp.CSS(`#matrix button[data-act="vo"][data-k='`+string(k)+`']`)))
	got := eval[[][2]string](t, ctx, `[...document.querySelectorAll('#matrix th.rh .stated-flaws')].map(s => [s.title, s.textContent])`)
	less := func(a, b [2]string) int { return strings.Compare(a[0]+"\x00"+a[1], b[0]+"\x00"+b[1]) }
	slices.SortFunc(got, less)
	slices.SortFunc(want, less)
	if !slices.Equal(got, want) {
		t.Errorf("the row headers give the flaws their variants state as %q, want %q", got, want)
	}

	// csv/loop, of one variant, states circular, which only its popover
	// gives.
	pop, _ := json.Marshal([]string{"input", rowOf(t, m, "csv/loop").Archive})
	name := `#matrix th.rh button.name[data-pop='` + string(pop) + `']`
	if n := eval[int](t, ctx, `document.querySelector(`+jsString(name)+`).closest('th').querySelectorAll('.stated-flaws').length`); n != 0 {
		t.Errorf("csv/loop's row header gives its flaws, %d wrappers, where today it gives none (#124)", n)
	}
	do(t, ctx, chromedp.Click(chromedp.CSS(name)))
	table := eval[[][]string](t, ctx, `[...document.querySelectorAll('#pop table tr')].map(tr => [...tr.children].map(c => c.textContent))`)
	if want := [][]string{{"variant", "kind", "states"}, {"base", "base", "circular"}}; !slices.EqualFunc(table, want, slices.Equal) {
		t.Errorf("csv/loop's popover's variants table is %q, want %q", table, want)
	}

	// calc reads circular, dangling and malformed, of which csv/prices
	// states none and csv/loop states circular. import reads none of them,
	// and so none of the flaws csv/loop states.
	reads := `(() => { const d = [...document.querySelectorAll('#hypercase .dim')].find(x => x.querySelector('.lab').textContent === 'reads'); return d ? d.querySelector('.val').textContent : ''; })()`
	for _, tt := range []struct{ input, test, want string }{
		{"csv/prices", "evaluate", "none of the flaws the input states"},
		{"csv/prices", "calc", "none of the flaws the input states"},
		{"csv/loop", "calc", "circular"},
		{"csv/loop", "import", "none of the flaws the input states"},
	} {
		c := hypercaseOf(t, rowOf(t, m, tt.input), tt.test)
		do(t, ctx, load(link(page, c.Address, "", "")))
		if got := eval[string](t, ctx, reads); got != tt.want {
			t.Errorf("%s's reads entry is %q, want %q", c.Address, got, tt.want)
		}
	}
}

// TestPerturbationsByLanguage: where the registries of two languages list
// a perturbation of one name, the popover of an input shows, for each
// language's variant, its own language's perturbation: its description,
// and the flaws it gives and keeps. Each label of one variant names its
// language, as name/lang, so the two variants' labels differ: in the
// popover's variants table and in its hypercase's input view. The two variants
// share a row, labelled with the perturbation's name alone, in the
// matrix and in the align control, and the row's header names each
// language, which opens its variant's input where it made one; a
// perturbation only one language lists keeps name/lang there. The toy's
// registries are Go's alone, so the model is given a Rust looped over the
// sheet corpus too, with a description, flaws and an owner of its own,
// whose variant the archives don't have.
func TestPerturbationsByLanguage(t *testing.T) {
	t.Parallel()
	_, m := serve(t, toy(t), "")
	const rust = "rust"
	var sheet *view.Corpus
	for i := range m.Corpora {
		if m.Corpora[i].Name == "sheet" {
			sheet = &m.Corpora[i]
		}
	}
	if sheet == nil {
		t.Fatal("the model has no sheet corpus")
	}
	i := slices.IndexFunc(sheet.Perturbations, func(p view.Perturbation) bool { return p.Name == "looped" })
	if i < 0 || sheet.Perturbations[i].Lang != lang.Go || len(sheet.Perturbations[i].Gives) == 0 {
		t.Fatalf("the sheet corpus's perturbations are %+v, and the test needs looped, Go's, which gives a flaw", sheet.Perturbations)
	}
	// The model lists a corpus's perturbations by name, then language.
	sheet.Perturbations = slices.Insert(sheet.Perturbations, i+1, view.Perturbation{
		Name: "looped", Lang: rust, Description: view.Text{{Text: "The other language's looped, which gives nothing."}},
		Gives: []string{}, Keeps: []string{}, Owner: "rust",
	})
	m.Matrix = view.NewMatrix(m)
	twice := rowOf(t, m, "sheet/twice")
	var variants []view.Variant
	for _, g := range m.Matrix.Rows {
		for _, in := range g.Inputs {
			if in.Archive == twice.Archive {
				variants = in.Variants
			}
		}
	}
	ctx := tab(t)
	page := servePage(t, m)
	do(t, ctx, load(page))
	pop, _ := json.Marshal([]string{"input", twice.Archive})
	do(t, ctx, chromedp.Click(chromedp.CSS(`#matrix th.rh button.name[data-pop='`+string(pop)+`']`)))
	rows := eval[[]string](t, ctx, `[...document.querySelectorAll('#pop table tr')].slice(1).map(tr => tr.lastElementChild.textContent)`)
	if len(rows) != len(variants) {
		t.Fatalf("sheet/twice's popover's variants table has %d rows, want %d, one for each variant: %q", len(rows), len(variants), rows)
	}
	flaws := func(ps []string) string {
		if len(ps) == 0 {
			return "nothing"
		}
		return strings.Join(ps, ", ")
	}
	looped := 0
	for j, v := range variants {
		if v.Kind != view.PerturbationVariant {
			continue
		}
		for _, p := range sheet.Perturbations {
			want := text(p.Description) + "gives " + flaws(p.Gives) + " keeps " + flaws(p.Keeps)
			switch own := p.Name == v.Name && p.Lang == v.Lang; {
			case own && !strings.Contains(rows[j], want):
				t.Errorf("sheet/twice's variant %s shows %q, want its own language's %s, %q", v.ID, rows[j], p.Name, want)
			case !own && strings.Contains(rows[j], text(p.Description)):
				t.Errorf("sheet/twice's variant %s shows %q, which has the description of the %s of %s", v.ID, rows[j], p.Name, p.Lang)
			case own && p.Name == "looped":
				looped++
			}
		}
	}
	if looped != 2 {
		t.Errorf("sheet/twice's popover shows %d variants of looped, want 2, Go's and Rust's", looped)
	}

	names := eval[[]string](t, ctx, `[...document.querySelectorAll('#pop table tr')].slice(1).map(tr => tr.firstElementChild.textContent)`)
	var goLooped view.Variant
	var labels []string
	for j, v := range variants {
		if v.Kind != view.PerturbationVariant {
			continue
		}
		label := v.Name + "/" + v.Lang
		if names[j] != label {
			t.Errorf("sheet/twice's popover names the variant %s %q, want %q", v.ID, names[j], label)
		}
		if v.Name == "looped" {
			labels = append(labels, label)
			if v.Lang == lang.Go {
				goLooped = v
			}
		}
	}
	if want := []string{"looped/go", "looped/rust"}; !slices.Equal(labels, want) {
		t.Fatalf("sheet/twice's variants of looped are labelled %q, want %q", labels, want)
	}
	vo, _ := json.Marshal(twice.Archive)
	do(t, ctx, load(page), chromedp.Click(chromedp.CSS(`#matrix [data-act="vo"][data-k='`+string(vo)+`']`)))
	rowLabels := eval[[]string](t, ctx, `[...document.querySelectorAll('#matrix th .vname')].map(e => e.textContent + ' | ' + e.title)`)
	// Each language's word in the row's header: its text, and whether it
	// opens its variant's input, by the input it opens.
	langWords := eval[[]string](t, ctx, `[...document.querySelectorAll('#matrix th.rh')].filter(th => th.querySelector('.vname')?.textContent === 'perturbation looped')
		.flatMap(th => [...th.querySelectorAll(':scope > button.fwact, :scope > .fw.lang')].map(e => e.textContent + ' ' + (e.dataset.open ? JSON.parse(e.dataset.open)[1] : 'none')))`)
	do(t, ctx, chromedp.Click(chromedp.CSS(`[data-set="mode"][data-v="align"]`)))
	options := eval[[]string](t, ctx, `[...document.querySelectorAll('select[data-f="align"] option')].map(o => o.textContent)`)
	if !slices.ContainsFunc(rowLabels, func(l string) bool { return l == "perturbation looped | perturbation looped" }) || slices.ContainsFunc(rowLabels, func(l string) bool { return strings.Contains(l, "looped/") }) {
		t.Errorf("sheet/twice's variants of looped have the rows %q, want one, labelled perturbation looped", rowLabels)
	}
	if want := []string{"go " + goLooped.Input, "rust none"}; !slices.Equal(langWords, want) {
		t.Errorf("the header of sheet/twice's row of looped names its languages %q, want %q: Go's opens its variant's input, and Rust's made none", langWords, want)
	}
	if !slices.ContainsFunc(options, func(o string) bool { return strings.HasPrefix(o, "perturbation looped (") }) || slices.ContainsFunc(options, func(o string) bool { return strings.Contains(o, "looped/") }) {
		t.Errorf("the align control offers %q, want perturbation looped, once", options)
	}
	// renamed is Go's alone.
	if !slices.ContainsFunc(rowLabels, func(l string) bool { return strings.HasPrefix(l, "perturbation renamed/go | perturbation renamed/go") }) {
		t.Errorf("no row of sheet/twice's variants is labelled perturbation renamed/go, with that title: %q", rowLabels)
	}
	if !slices.ContainsFunc(options, func(o string) bool { return strings.HasPrefix(o, "perturbation renamed/go (") }) {
		t.Errorf("the align control offers no perturbation renamed/go: %q", options)
	}
	do(t, ctx, load(page), chromedp.Click(chromedp.CSS(`#matrix [data-act="vo"][data-k='`+string(vo)+`']`)),
		chromedp.Click(chromedp.CSS(`#matrix `+opener(twice.Archive, goLooped.Input, ""))))
	if got := eval[string](t, ctx, `document.querySelector('#hypercase .d-input .val').textContent`); !strings.HasSuffix(got, " perturbation looped/go") {
		t.Errorf("the input view of sheet/twice's variant %s names its input %q, want it to end perturbation looped/go", goLooped.ID, got)
	}
}

// TestClosedGapSince: given a base, a gap added on a hypercase whose
// test passed is a closed gap: the hypercase's modal labels it so, and
// says the change added one; and the legend gives gap as a known gap
// opened or moved, or a gap removed, since a gap that closes while
// still in gaps fails the run instead.
func TestClosedGapSince(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const archive = "step11/testdata/csv/prices.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	a := txtar.Parse(data)
	a.Files = append(a.Files, txtar.File{Name: "gaps", Data: []byte(fmt.Sprintf("%s calc should fail here\n", goTest("calc")))})
	g.Write(map[string]string{archive: string(txtar.Format(a))})
	page, m := serve(t, g, "HEAD")
	c := hypercaseOf(t, rowOf(t, m, "csv/prices"), "calc")
	if c.State != "passed" {
		t.Fatalf("%s's outcome says %s, and the test needs passed", c.Address, c.State)
	}
	ctx := tab(t)
	do(t, ctx, load(link(page, c.Address, "", "")))
	dim := func(label string) string {
		return eval[string](t, ctx, `(() => { const d = [...document.querySelectorAll('#hypercase .dim')].find(x => x.querySelector('.lab').textContent.startsWith(`+jsString(label)+`)); return d ? d.querySelector('.val').textContent : ''; })()`)
	}
	if got := dim("closed gap"); got != "calc should fail here" {
		t.Errorf("the hypercase's closed gap reads %q, want its gap's text", got)
	}
	if got := dim("known gap"); got != "" {
		t.Errorf("the hypercase has a known gap, %q, though its gap is closed", got)
	}
	if got := dim("since"); !strings.HasPrefix(got, "closed gap added") {
		t.Errorf("the hypercase's change reads %q, want it to say a closed gap was added", got)
	}
	legend := eval[string](t, ctx, `[...document.querySelectorAll('#legend li')].map(l => l.textContent).find(x => x.includes('a known gap opened')) || ''`)
	if !strings.HasSuffix(legend, "gap a known gap opened or moved, or a gap removed") {
		t.Errorf("the legend's gap reads %q, want a known gap opened or moved, or a gap removed", legend)
	}
}

// TestChangeMarkWords: given a base, the header counts the base cases with a
// change by mark, each under the mark's own word, as the legend
// names it: two whose gaps the change removed, on hypercases whose tests
// pass, count as 2 gap, which no reader takes for two known gaps.
func TestChangeMarkWords(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const archive = "step11/testdata/csv/prices.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	a := txtar.Parse(data)
	a.Files = append(a.Files, txtar.File{Name: "gaps", Data: []byte(fmt.Sprintf("%s calc should fail here\n%s format should fail here\n", goTest("calc"), goTest("format")))})
	g.Write(map[string]string{archive: string(txtar.Format(a))})
	g.Commit("the toy, with two closed gaps")
	g.Write(map[string]string{archive: string(data)})
	page, m := serve(t, g, "HEAD")
	if m.Changes == nil || !slices.Contains(m.Changes.Marks, view.MarkCount{Mark: view.MarkGap, N: 2}) {
		t.Fatalf("the model counts the change's marks as %+v, and the test needs two base cases marked gap", m.Changes)
	}
	ctx := tab(t)
	do(t, ctx, load(page))
	stat := eval[string](t, ctx, `[...document.querySelectorAll('.stat')].map(e => e.textContent).find(x => x.includes('with a change')) || ''`)
	if !strings.Contains(stat, "· 2 gap ·") {
		t.Errorf("the header counts the change's marks as %q, want 2 gap, under the mark's own word", stat)
	}
}

// TestSharedGapLabel: a hypercase of a hand-written variant that the base's
// variant/* line marks names the line as the base's in its modal, after
// the line's text, and the base's hypercase, which its own line marks, names
// no such line.
func TestSharedGapLabel(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	page, m := serve(t, g, "")
	ctx := tab(t)
	dim := func(label string) string {
		return eval[string](t, ctx, `(() => { const d = [...document.querySelectorAll('#hypercase .dim')].find(x => x.querySelector('.lab').textContent.startsWith(`+jsString(label)+`)); return d ? d.querySelector('.val').textContent : ''; })()`)
	}
	const text = "A negative number is valid, and evaluates to itself. Waits on sheets#3."
	for _, tt := range []struct {
		input, want string
	}{
		{"sheet/negative/variant/doubled", text + " the base’s variant/* line, which marks each hand-written variant’s hypercase whose failure is the base’s"},
		{"sheet/negative", text},
	} {
		c := hypercaseOf(t, rowOf(t, m, tt.input), "calc")
		do(t, ctx, load(link(page, c.Address, "", "")))
		if got := dim("known gap"); got != tt.want {
			t.Errorf("%s's known gap reads %q, want %q", c.Address, got, tt.want)
		}
	}
}

// TestSharedGapSince: given a base, a hand-written variant's hypercase whose
// base's variant/* line the head removes says the change removed a known
// gap, and names the line as the base's.
func TestSharedGapSince(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const archive = "step11/testdata/sheet/negative.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	line := fmt.Sprintf("variant/* %s A negative number is valid, and evaluates to itself. Waits on sheets#3.\n", goTest("calc"))
	if !strings.Contains(string(data), line) {
		t.Fatalf("%s lacks the line %q, which the test removes", archive, line)
	}
	g.Write(map[string]string{archive: strings.Replace(string(data), line, "", 1)})
	page, m := serve(t, g, "HEAD")
	c := hypercaseOf(t, rowOf(t, m, "sheet/negative/variant/doubled"), "calc")
	ctx := tab(t)
	do(t, ctx, load(link(page, c.Address, "", "")))
	got := eval[string](t, ctx, `(() => { const d = [...document.querySelectorAll('#hypercase .dim')].find(x => x.querySelector('.lab').textContent.startsWith('since')); return d ? d.querySelector('.val').textContent : ''; })()`)
	if want := "known gap removed A negative number is valid, and evaluates to itself. Waits on sheets#3. the base’s variant/* line"; !strings.HasPrefix(got, want) {
		t.Errorf("the hypercase's change reads %q, want it to start %q", got, want)
	}
}

// TestVariantGapWord: a gap that marks a perturbation's variant itself
// shows on the variant's row header as the words known gap, whose title
// gives the gap's text, and on no other row's header.
func TestVariantGapWord(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const archive = "step11/testdata/sheet/negative.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	const gap = "looped puts A1 on a cycle of its own. Waits on sheets#3."
	if !strings.Contains(string(data), "\n-- gaps --\n") {
		t.Fatalf("%s has no gaps section, which the test adds a line to", archive)
	}
	g.Write(map[string]string{archive: strings.Replace(string(data), "\n-- gaps --\n", "\n-- gaps --\nperturbation/looped/go * "+gap+"\n", 1)})
	page, m := serve(t, g, "")
	ctx := tab(t)
	k, _ := json.Marshal(rowOf(t, m, "sheet/negative").Archive)
	do(t, ctx, load(page), chromedp.Click(chromedp.CSS(`#matrix button[data-act="vo"][data-k='`+string(k)+`']`)))
	got := eval[[][]string](t, ctx, `[...document.querySelectorAll('#matrix th.rh .fw.gap')].map(e => [e.closest('th').querySelector('.vname').textContent, e.innerText, e.title])`)
	if want := [][]string{{"perturbation looped/go", "known gap", "a gap marks the variant: " + gap}}; !slices.EqualFunc(got, want, slices.Equal) {
		t.Errorf("the row headers that give a known gap are %q, want %q", got, want)
	}
}

// TestVariantGapStates: a known gap that marks a perturbation's variant
// itself is an item of the known gaps' list, under the issue it names,
// naming the variant with its language, with no test, whose disclosure
// shows the gap's text. Where its row says the gap is closed, the
// variant's header says closed gap, and the gap is an item of the
// closed gaps' list, and no known gap; where its row says the archive
// doesn't record the variant, the header says unrecorded gap, and the
// gap is in neither list.
func TestVariantGapStates(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const archive = "step11/testdata/sheet/negative.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, archive))
	if err != nil {
		t.Fatal(err)
	}
	const gap = "looped puts A1 on a cycle of its own. Waits on sheets#3."
	if !strings.Contains(string(data), "\n-- gaps --\n") {
		t.Fatalf("%s has no gaps section, which the test adds a line to", archive)
	}
	g.Write(map[string]string{archive: strings.Replace(string(data), "\n-- gaps --\n", "\n-- gaps --\nperturbation/looped/go * "+gap+"\n", 1)})
	_, m := serve(t, g, "")
	const looped = "sheet/negative/perturbation/looped/go"
	var row *view.Row
	for ci := range m.Corpora {
		for ri := range m.Corpora[ci].Rows {
			if m.Corpora[ci].Rows[ri].Input == looped {
				row = &m.Corpora[ci].Rows[ri]
			}
		}
	}
	if row == nil || row.Gap == nil || row.GapClosed || row.GapUnrecorded {
		t.Fatalf("the model's row of %s is %+v, and the test needs one a known gap marks", looped, row)
	}
	// item returns the key of the variant's item in a to-do list, or "".
	item := func(kind string) string {
		for _, l := range m.Todo.Lists {
			for _, gr := range l.Groups {
				for _, c := range gr.Hypercases {
					if l.Kind == kind && c.Input == looped && c.Test == "" {
						return c.Key
					}
				}
			}
		}
		return ""
	}
	ctx := tab(t)
	k, _ := json.Marshal(row.Archive)
	for _, tt := range []struct {
		name               string
		closed, unrecorded bool
		word, list         string
	}{
		{"known", false, false, "known gap", view.TodoGaps},
		{"closed", true, false, "closed gap", view.TodoClosed},
		{"unrecorded", false, true, "unrecorded gap", ""},
	} {
		row.GapClosed, row.GapUnrecorded = tt.closed, tt.unrecorded
		m.AddTodo()
		page := servePage(t, m)
		do(t, ctx, load(page), chromedp.Click(chromedp.CSS(`#matrix button[data-act="vo"][data-k='`+string(k)+`']`)))
		words := eval[[]string](t, ctx, `[...document.querySelectorAll('#matrix th.rh')].filter(th => th.querySelector('.vname')?.textContent === 'perturbation looped/go').map(th => [...th.querySelectorAll('.fw[title^="a gap marks the variant"]')].map(e => e.innerText).join(' '))`)
		if want := []string{tt.word}; !slices.Equal(words, want) {
			t.Errorf("%s: the variant's header says %q, want %q", tt.name, words, want)
		}
		for _, kind := range []string{view.TodoGaps, view.TodoClosed} {
			if key := item(kind); (key != "") != (kind == tt.list) {
				t.Errorf("%s: the variant's item in the list %s is %q", tt.name, kind, key)
			}
		}
		if tt.list == "" {
			continue
		}
		disc := `#tl-` + tt.list + ` button.tdisc[data-tp="` + item(tt.list) + `"]`
		do(t, ctx, load(todo(page)), chromedp.Click(chromedp.CSS(disc)))
		got := eval[[]string](t, ctx, `(() => {
			const it = document.querySelector(`+jsString(disc)+`).closest('.it');
			let h = it.previousElementSibling;
			while (h && !h.classList.contains('tgh')) h = h.previousElementSibling;
			return [it.querySelector('.c-v').innerText, it.querySelector('.c-t').innerText, it.nextElementSibling.innerText, h ? h.textContent : ''];
		})()`)
		group := ""
		if tt.list == view.TodoGaps {
			group = "sheets#3"
		}
		if len(got) != 4 || got[0] != "perturbation looped/go" || got[1] != "" || got[2] != gap || !strings.HasPrefix(got[3], group) {
			t.Errorf("%s: the variant's item shows %q, want the variant, no test, the gap's text %q and the group %q", tt.name, got, gap, group)
		}
	}
}

// legendGroup is a group of the legend, as the page shows it: its title,
// and each entry's term, where it has one, and words.
type legendGroup struct {
	Title   string     `json:"title"`
	Entries [][]string `json:"entries"`
}

const legendJS = `[...document.querySelectorAll('#legend .lg')].map(g => ({
  title: g.querySelector('h4').textContent,
  entries: [...g.querySelectorAll('li')].map(li => [(li.querySelector('.fw') || {}).textContent || '', (li.querySelector('.what') || {}).textContent || '']),
}))`

// TestLegendWords: the legend's groups are titled, and its entries say
// what they mean, in plain words: of one revision, the result of the hypercases
// and what the matrix shows; of a change, the result after it,
// what changed, first naming the revisions the page calls before and
// after, and what the matrix shows. No mark's dot has a title, which would
// say other words than its entry's.
func TestLegendWords(t *testing.T) {
	t.Parallel()
	g := toy(t)
	commit := g.Commit("the toy")
	const archive = "step11/testdata/csv/prices.txtar"
	data := merged(t, g, archive)
	was := fmt.Sprintf("-- %s --\n4,6,10\n", calcStdout)
	if !strings.Contains(string(data), was) {
		t.Fatalf("%s has no %q, which the test changes", archive, was)
	}
	shows := legendGroup{"what the matrix shows", [][]string{
		{"hypercases", "the number of hypercases"},
		{"n/a", "skipped by the test’s probe, not counted"},
		{"unreached", "why no test reaches the input"},
		{"total", "the total of the entries below it or beside it"},
	}}
	one := []legendGroup{
		{"result", [][]string{{"failed", "a hypercase fails"}, {"gap", "a known gap: a gap marks a hypercase whose test fails"}, {"passed", "every hypercase passes"}}},
		shows,
	}
	page, _ := serve(t, g, "")
	ctx := tab(t)
	do(t, ctx, load(page))
	if got := eval[[]legendGroup](t, ctx, legendJS); !reflect.DeepEqual(got, one) {
		t.Errorf("the legend of one revision reads %q, want %q", got, one)
	}
	untitledDots(t, ctx, "one revision")

	write(t, g, map[string]string{archive: strings.Replace(string(data), was, fmt.Sprintf("-- %s --\n4,6,11\n", calcStdout), 1)})
	page, m := serve(t, g, "HEAD")
	if m.Changes == nil {
		t.Fatal("the view of the change has no changes")
	}
	changed := legendGroup{"what changed", [][]string{
		{"before", "HEAD · the toy · " + commit[:12]},
		{"after", "the files on disk"},
		{"", "added, or only after"},
		{"", "removed, or only before"},
		{"", "changed"},
	}}
	for _, k := range view.Kinds {
		changed.Entries = append(changed.Entries, []string{"", k})
	}
	changed.Entries = append(changed.Entries, []string{"", "in 3 variants"})
	shows.Entries = append(slices.Clone(shows.Entries), []string{"unchanged", "nothing changed"})
	two := []legendGroup{
		{"result after the change", [][]string{{"failed", "a hypercase fails"}, {"gap", "a known gap opened or moved, or a gap removed"}, {"passed", "no hypercase fails"}}},
		changed,
		shows,
	}
	do(t, ctx, load(page))
	if got := eval[[]legendGroup](t, ctx, legendJS); !reflect.DeepEqual(got, two) {
		t.Errorf("the legend of a change reads %q, want %q", got, two)
	}
	untitledDots(t, ctx, "a change")
}

// untitledDots fails where the legend of the page loaded in ctx, of what
// is named, has no mark's dot, or a dot with a title.
func untitledDots(t *testing.T, ctx context.Context, of string) {
	t.Helper()
	n := eval[[]int](t, ctx, `[document.querySelectorAll('#legend .dot').length, document.querySelectorAll('#legend .dot[title]').length]`)
	if n[0] == 0 || n[1] != 0 {
		t.Errorf("the legend of %s has %d marks' dots, %d with a title, want some, none with one", of, n[0], n[1])
	}
}

// matrixBox is where the matrix and the legend are in their pane, in CSS
// pixels: the pane's content box's edges, the matrix's edges, and the
// space from the matrix's bottom to the legend's top, with the legend's
// top border's width.
type matrixBox struct {
	Left       float64 `json:"left"`
	Right      float64 `json:"right"`
	TableLeft  float64 `json:"tableLeft"`
	TableRight float64 `json:"tableRight"`
	Gap        float64 `json:"gap"`
	Rule       string  `json:"rule"`
}

const matrixBoxJS = `(() => {
  const pane = document.getElementById('matrix-pane'), t = document.querySelector('#matrix table.hx'), lg = document.getElementById('legend');
  pane.scrollLeft = 0;
  const s = getComputedStyle(pane), p = pane.getBoundingClientRect(), r = t.getBoundingClientRect();
  const left = p.left + pane.clientLeft + parseFloat(s.paddingLeft);
  return {
    left, right: p.left + pane.clientLeft + pane.clientWidth - parseFloat(s.paddingRight),
    tableLeft: r.left, tableRight: r.right,
    gap: lg.getBoundingClientRect().top - r.bottom, rule: getComputedStyle(lg).borderTopWidth,
  };
})()`

// TestMatrixLayout: the matrix is centered in its pane where it is
// narrower than the pane, and starts at the pane's left edge where it is
// wider, so the pane scrolls to all of it; the legend is 32px below it at
// least, under a rule.
func TestMatrixLayout(t *testing.T) {
	t.Parallel()
	page, _ := serve(t, toy(t), "")
	for _, width := range []int64{2600, 700} {
		ctx := tabSized(t, width, 900)
		do(t, ctx, load(page))
		b := eval[matrixBox](t, ctx, matrixBoxJS)
		switch wide := b.TableRight-b.TableLeft > b.Right-b.Left; {
		case wide && math.Abs(b.TableLeft-b.Left) > 0.5:
			t.Errorf("at %dpx, the matrix is wider than its pane, and starts %.1fpx from the pane's left edge, want 0: %+v", width, b.TableLeft-b.Left, b)
		case !wide && math.Abs((b.TableLeft-b.Left)-(b.Right-b.TableRight)) > 1:
			t.Errorf("at %dpx, the matrix is %.1fpx from its pane's left edge and %.1fpx from its right, want it centered: %+v", width, b.TableLeft-b.Left, b.Right-b.TableRight, b)
		}
		if width == 2600 && b.TableRight-b.TableLeft > b.Right-b.Left || width == 700 && b.TableRight-b.TableLeft <= b.Right-b.Left {
			t.Errorf("at %dpx, the matrix is %.0fpx wide, in a pane of %.0fpx, and the test needs it narrower at 2600px and wider at 700px", width, b.TableRight-b.TableLeft, b.Right-b.Left)
		}
		if b.Gap < 32 || b.Rule != "1px" {
			t.Errorf("at %dpx, the legend is %.1fpx below the matrix, under a rule of %s, want 32px at least, under a rule of 1px", width, b.Gap, b.Rule)
		}
	}
}

// rowState is what the matrix shows of one input's row, and what the
// page's hash keeps of its open axes.
type rowState struct {
	// Variants is how many rows of variants follow the input's row.
	Variants int `json:"variants"`
	// Spans is how many rows the row's entry under each test covers, and
	// Totals whether that entry is a total over the rows below it, each in
	// the matrix's order of tests, leaving out its first.
	Spans  []int  `json:"spans"`
	Totals []bool `json:"totals"`
	// Handle is whether the row's handle for its variants shows them open.
	Handle bool `json:"handle"`
	// Vo is the inputs whose variants the hash says are open, and Keys the
	// keys of the hash's matrix state.
	Vo   []string `json:"vo"`
	Keys []string `json:"keys"`
	// HTML is the whole matrix.
	HTML string `json:"html"`
}

// TestEntryOpensRow: a click on a base case's entry opens its input's
// variants for every test, as the handle beside the input's name does: the
// input's row then has a row for each variant below it, each test's entry
// in it is a total over those rows and covers its own row alone, the handle
// shows the variants open, and the hash names the input among those whose
// variants are open and keeps nothing for the one base case. The matrix is
// then the one a click on the handle makes. A click on any test's total in
// the open row closes it again, whichever of the two opened it.
func TestEntryOpensRow(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	archive := rowOf(t, m, "sheet/prices").Archive
	// nv is how many variants the input has, its base among them.
	nv := 0
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			if r.Archive == archive {
				nv++
			}
		}
	}
	if nv < 2 {
		t.Fatalf("sheet/prices has %d variants, and the test needs two at least", nv)
	}
	// The matrix's first test, import, reaches no input of the row's group,
	// so its entry stands for every row of the group and is in none of
	// these.
	tests := m.Matrix.Tests[1:]
	pop, _ := json.Marshal([]string{"input", archive})
	row := `document.querySelector(` + jsString(`#matrix tr:has(th.rh button.name[data-pop='`+string(pop)+`'])`) + `)`
	const under = `((tr, j) => [...tr.querySelectorAll('td.c')].find(td => { const c = Number(td.dataset.rc.split(',')[1]); return c <= j && j < c + td.colSpan; }))`
	ctx := tab(t)
	state := func() rowState {
		t.Helper()
		return eval[rowState](t, ctx, `(() => {
			const tr = `+row+`, tds = Array.from({ length: `+strconv.Itoa(len(tests))+` }, (_, j) => `+under+`(tr, j + 1));
			let variants = 0;
			for (let n = tr.nextElementSibling; n && n.classList.contains('r-variant'); n = n.nextElementSibling) variants++;
			const st = JSON.parse(new URLSearchParams(location.hash.slice(1)).get('m') || '{}');
			return {
				variants, spans: tds.map(td => td ? td.rowSpan : 0), totals: tds.map(td => !!td && td.classList.contains('sub')),
				handle: tr.querySelector('button[data-act="vo"]').classList.contains('open'),
				vo: st.vo || [], keys: Object.keys(st).sort(), html: document.getElementById('matrix').innerHTML,
			};
		})()`)
	}
	click := func(test string) {
		t.Helper()
		eval[bool](t, ctx, `(`+under+`(`+row+`, `+strconv.Itoa(slices.Index(m.Matrix.Tests, goTest(test)))+`).click(), true)`)
	}
	handle := func() {
		t.Helper()
		k, _ := json.Marshal(archive)
		do(t, ctx, chromedp.Click(chromedp.CSS(`#matrix button[data-act="vo"][data-k='`+string(k)+`']`)))
	}
	ones, all, none := make([]int, len(tests)), make([]bool, len(tests)), make([]bool, len(tests))
	for i := range tests {
		ones[i], all[i] = 1, true
	}
	check := func(what string, got rowState, open bool) {
		t.Helper()
		variants, totals, vo := 0, none, []string{}
		if open {
			variants, totals, vo = nv, all, []string{archive}
		}
		if got.Variants != variants || !slices.Equal(got.Spans, ones) || !slices.Equal(got.Totals, totals) || got.Handle != open {
			t.Errorf("%s, the input's row has %d rows of variants below it, its entries under %q cover %v rows and are totals over the rows below: %v, and its handle shows the variants open: %v; want %d rows, each entry over 1 row, totals: %v, and the handle open: %v",
				what, got.Variants, tests, got.Spans, got.Totals, got.Handle, variants, totals, open)
		}
		if !slices.Equal(got.Vo, vo) || slices.Contains(got.Keys, "ho") {
			t.Errorf("%s, the hash says the variants of %q are open, in a state with the keys %q; want %q, and no key for one base case", what, got.Vo, got.Keys, vo)
		}
	}

	do(t, ctx, load(page))
	shut := state()
	check("as the page opens", shut, false)
	handle()
	byHandle := state()
	check("after a click on the row's handle", byHandle, true)
	if byHandle.HTML == shut.HTML {
		t.Fatal("the row's handle changes nothing of the matrix, and the test needs it to")
	}

	do(t, ctx, load(page))
	click("evaluate")
	byEntry := state()
	check("after a click on the row's entry under evaluate", byEntry, true)
	if byEntry.HTML != byHandle.HTML {
		t.Errorf("after a click on the row's entry under evaluate, the matrix isn't the one a click on the row's handle makes: %d bytes, want the handle's %d", len(byEntry.HTML), len(byHandle.HTML))
	}
	click("calc")
	if got := state(); got.HTML != shut.HTML {
		check("after a click on the open row's total under calc", got, false)
		t.Errorf("after a click on the open row's total under calc, the matrix isn't the one the page opened with: %d bytes, want %d", len(got.HTML), len(shut.HTML))
	}
	handle()
	click("evaluate")
	if got := state(); got.HTML != shut.HTML {
		check("after a click on the total under evaluate of a row its handle opened", got, false)
		t.Errorf("after a click on the total under evaluate of a row its handle opened, the matrix isn't the one the page opened with: %d bytes, want %d", len(got.HTML), len(shut.HTML))
	}
}

// groups is what the matrix draws of its groups of rows: an input's row
// and the rows open under it.
type groups struct {
	// Bad lists each header and entry whose indent or whose line below is
	// not the one its place in a group asks for.
	Bad []string `json:"bad"`
	// Dotted is how many entries have a dotted line below, Indented how
	// many are indented, Wide how many of the indented ones stand under
	// more than one test, and Tall how many entries cover an input's row
	// and rows under it.
	Dotted   int `json:"dotted"`
	Indented int `json:"indented"`
	Wide     int `json:"wide"`
	Tall     int `json:"tall"`
	// Pad is the left padding of an entry in an input's row.
	Pad string `json:"pad"`
}

// groupsJS reads the groups against the row headers' own levels, which
// the page had before it drew groups: a row is under an input where its
// header is of level 1 or 2.
const groupsJS = `(() => {
  const trs = [...document.querySelectorAll('#matrix tbody tr')];
  const head = tr => tr.querySelector('th.rh');
  const lvl = tr => { const th = head(tr); return th && th.classList.contains('lvl2') ? 2 : th && th.classList.contains('lvl1') ? 1 : 0; };
  const inner = n => n + 1 < trs.length && lvl(trs[n + 1]) > 0;
  const css = (e, p) => getComputedStyle(e)[p];
  const out = { bad: [], dotted: 0, indented: 0, wide: 0, tall: 0, pad: '' };
  const top = trs.find(tr => lvl(tr) === 0 && tr.querySelector('td.c'));
  out.pad = css(top.querySelector('td.c'), 'paddingLeft');
  trs.forEach((tr, i) => {
    const th = head(tr);
    if (th && css(th, 'borderBottomStyle') !== (inner(i) ? 'dotted' : 'solid')) out.bad.push('row ' + i + ' header: the line below is ' + css(th, 'borderBottomStyle'));
    for (const td of tr.querySelectorAll('td.c')) {
      const line = inner(i + td.rowSpan - 1) ? 'dotted' : 'solid', pad = lvl(tr) ? css(th, 'paddingLeft') : out.pad;
      const at = 'row ' + i + ' entry ' + td.dataset.rc + ' over ' + td.rowSpan + ' rows';
      if (css(td, 'borderBottomStyle') !== line) out.bad.push(at + ': the line below is ' + css(td, 'borderBottomStyle') + ', want ' + line);
      if (css(td, 'paddingLeft') !== pad) out.bad.push(at + ': the indent is ' + css(td, 'paddingLeft') + ', want ' + pad);
      if (css(td, 'borderBottomStyle') === 'dotted') out.dotted++;
      if (css(td, 'paddingLeft') !== out.pad) { out.indented++; if (td.colSpan > 1) out.wide++; }
      if (lvl(tr) === 0 && td.rowSpan > 1 && lvl(trs[i + 1]) > 0) out.tall++;
    }
  });
  return out;
})()`

// TestRowGroups: an input's row and the rows open under it show as one
// group. An entry in a variant's row is indented as far as that row's
// header is, an entry under several tests as one included, and an entry in
// an input's row is not. The line below a header or an entry is dotted
// where the row below it is under the same input, and solid elsewhere: so
// the group's last row ends in a solid line, and an entry that covers the
// rows of several inputs, as the entry of a test that reaches none of them
// does, takes the line of the last row it covers. With no input open, no
// line is dotted and no entry indented. An entry a click acts on has no
// mark in it.
func TestRowGroups(t *testing.T) {
	t.Parallel()
	page, m := serve(t, toy(t), "")
	ctx := tab(t)
	do(t, ctx, load(page))
	if got := eval[groups](t, ctx, groupsJS); len(got.Bad) > 0 || got.Dotted != 0 || got.Indented != 0 {
		t.Errorf("with no input open, %d entries have a dotted line below and %d are indented, want none: %q", got.Dotted, got.Indented, got.Bad)
	}
	// stray has a variant whose entry stands under three tests as one, and
	// twice is the last input of its row group, which import's one entry
	// covers every row of.
	for _, input := range []string{"sheet/stray", "sheet/twice"} {
		k, _ := json.Marshal(rowOf(t, m, input).Archive)
		do(t, ctx, chromedp.Click(chromedp.CSS(`#matrix button[data-act="vo"][data-k='`+string(k)+`']`)))
	}
	got := eval[groups](t, ctx, groupsJS)
	if len(got.Bad) > 0 {
		t.Errorf("with stray and twice open, %d headers and entries are not drawn as their group asks:\n%s", len(got.Bad), strings.Join(got.Bad, "\n"))
	}
	if got.Dotted == 0 || got.Indented == 0 || got.Wide == 0 || got.Tall == 0 {
		t.Errorf("with stray and twice open, %d entries have a dotted line below, %d are indented, %d of those under several tests, and %d cover an input's row and rows under it; the test needs one of each at least", got.Dotted, got.Indented, got.Wide, got.Tall)
	}
	if mark := eval[string](t, ctx, `getComputedStyle(document.querySelector('#matrix td.act'), '::after').content`); mark != "none" {
		t.Errorf("an entry a click acts on has a mark in it, of the content %s, want none", mark)
	}
}

// TestInputLabels: an input's row is named by its archive's name, or,
// where its row group has inputs of more than one corpus, whose archives'
// names can repeat, by the input's address, which names its corpus too.
// So is an input only the base has.
func TestInputLabels(t *testing.T) {
	t.Parallel()
	g := toy(t)
	_, m := serve(t, g, "")
	const csvPrices, sheetPrices = "step11/testdata/csv/prices.txtar", "step11/testdata/sheet/prices.txtar"
	ctx := tab(t)
	labels := func() map[string]string {
		got := map[string]string{}
		for _, archive := range []string{csvPrices, sheetPrices} {
			pop, _ := json.Marshal([]string{"input", archive})
			got[archive] = eval[string](t, ctx, `(document.querySelector(`+jsString(`#matrix th.rh button.name[data-pop='`+string(pop)+`']`)+`) || {}).textContent || ''`)
		}
		return got
	}
	do(t, ctx, load(servePage(t, m)))
	if got, want := labels(), map[string]string{csvPrices: "prices", sheetPrices: "prices"}; !maps.Equal(got, want) {
		t.Errorf("each corpus in a row group of its own, the inputs are named %q, want %q", got, want)
	}
	// Given the sheet corpus's type, the csv corpus shares its row group.
	var sheetType string
	for _, c := range m.Corpora {
		if c.Name == "sheet" {
			sheetType = c.Type
		}
	}
	for i := range m.Corpora {
		if m.Corpora[i].Name == "csv" {
			m.Corpora[i].Type = sheetType
		}
	}
	m.Matrix = view.NewMatrix(m)
	do(t, ctx, load(servePage(t, m)))
	if got, want := labels(), map[string]string{csvPrices: "csv/prices", sheetPrices: "sheet/prices"}; !maps.Equal(got, want) {
		t.Errorf("in a row group of two corpora, the inputs are named %q, want %q", got, want)
	}
	// Given that as the base, and a head without the csv corpus's prices,
	// the input only the base has is named by its address too.
	if err := os.Remove(filepath.Join(g.Dir, csvPrices)); err != nil {
		t.Fatal(err)
	}
	_, head := serve(t, g, "")
	for i := range head.Corpora {
		if head.Corpora[i].Name == "csv" {
			head.Corpora[i].Type = sheetType
		}
	}
	head.Matrix = view.NewMatrix(head)
	head.Changes = view.Compare(m, head, nil)
	do(t, ctx, load(servePage(t, head)))
	if got := eval[string](t, ctx, `(document.querySelector('#matrix th.rh.gone > code') || {}).textContent || ''`); got != "csv/prices" {
		t.Errorf("in a row group of two corpora, the input only the base has is named %q, want %q", got, "csv/prices")
	}
}

// TestCrossCheckGroups: a cross-check by pattern pairs its tests in groups,
// and the page draws each group as it draws a cross-check of the group's
// tests. Each test's header has the cross-check with its own group's
// counts, each entry of a group's test carries the group's sign for its
// row, the pointer on an entry outlines its own group's tests and entries
// alone, and the cross-check's popover from either group lists its
// patterns and that group's tests. The model gives the groups: which tests
// a pattern pairs is crosscheck.Pairs's to say, in TestPairs, and the toy's
// tests have no names a pattern pairs, so these groups are of its tests,
// under patterns of the form a project would give.
func TestCrossCheckGroups(t *testing.T) {
	t.Parallel()
	_, m := serve(t, toy(t), "")
	const (
		divide = "step11/testdata/sheet/divide.txtar"
		prices = "step11/testdata/sheet/prices.txtar"
	)
	imp, calc, parse, format, resolve, evaluate := goTest("import"), goTest("calc"), goTest("parse"), goTest("format"), goTest("resolve"), goTest("evaluate")
	// The matrix's headers name the tests, each in Go alone.
	names := map[string]string{imp: "import", calc: "calc", parse: "parse", format: "format", resolve: "resolve", evaluate: "evaluate"}
	th := func(test string) string { return fmt.Sprintf("test %s", names[test]) }
	tests := slices.Clone(m.Matrix.Tests)
	if want := []string{imp, calc, parse, format, resolve, evaluate}; !slices.Equal(tests, want) {
		t.Fatalf("the matrix's tests are %q, want %q", tests, want)
	}
	m.CrossChecks = []view.CrossCheck{{
		Name: "twins", Description: view.Text{{Text: "Each test commits its twin's files."}}, Package: "step11",
		Tests: []string{"*-twin", "*"}, Files: []string{},
		Groups: []view.CrossCheckGroup{
			{Tests: []string{calc, parse}, Inputs: []view.CrossCheckInput{
				{Inputs: []string{"sheet/divide", "sheet/divide"}, Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{"sheet/prices", "sheet/prices"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			}},
			{Tests: []string{format, resolve}, Inputs: []view.CrossCheckInput{
				{Inputs: []string{"sheet/prices", "sheet/prices"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			}},
		},
	}}
	ctx := tab(t)
	do(t, ctx, load(servePage(t, m)))

	lines := eval[map[string][]string](t, ctx, `Object.fromEntries([...document.querySelectorAll('#matrix th.test')].map(th => [th.querySelector('button.name').textContent, [...th.querySelectorAll('.crosscheck')].map(x => x.textContent)]))`)
	const first, second = "cross-check twins = 1 ≠ 1", "cross-check twins = 1"
	for test, want := range map[string][]string{imp: {}, calc: {first}, parse: {first}, format: {second}, resolve: {second}, evaluate: {}} {
		if got := lines[names[test]]; !slices.Equal(got, want) {
			t.Errorf("under %s's name, the cross-checks are %q, want %q", test, got, want)
		}
	}
	rowJS := func(archive string) string {
		pop, _ := json.Marshal([]string{"input", archive})
		return `document.querySelector(` + jsString(`#matrix tr:has(th.rh button.name[data-pop='`+string(pop)+`'])`) + `)`
	}
	const under = `((tr, j) => [...tr.querySelectorAll('td.c')].find(td => { const c = Number(td.dataset.rc.split(',')[1]); return c <= j && j < c + td.colSpan; }))`
	entry := func(archive, test string) string {
		return under + `(` + rowJS(archive) + `, ` + strconv.Itoa(slices.Index(tests, test)) + `)`
	}
	signs := func(archive string) string {
		return eval[string](t, ctx, `(() => {
			const names = `+jsString(strings.Join(tests, " "))+`.split(' '), tr = `+rowJS(archive)+`;
			return [...tr.querySelectorAll('td.c')].filter(td => td.dataset.rc.split(',')[1] !== '0').map(td => {
				const c = Number(td.dataset.rc.split(',')[1]);
				return names.slice(c, c + td.colSpan).join('+') + ':' + [...td.querySelectorAll('.lks > .lk')].map(x => x.textContent).join('');
			}).join(' ');
		})()`)
	}
	for archive, want := range map[string]string{
		prices: fmt.Sprintf("%s:= %s:= %s:= %s:= %s:", calc, parse, format, resolve, evaluate),
		divide: fmt.Sprintf("%s:≠ %s:≠ %s: %s: %s:", calc, parse, format, resolve, evaluate),
	} {
		if got := signs(archive); got != want {
			t.Errorf("in %s's row, the signs are %q, want %q", archive, got, want)
		}
	}
	outlined := func(js string) []string {
		eval[bool](t, ctx, `(`+js+`).dispatchEvent(new MouseEvent('mouseover', {bubbles: true}))`)
		return eval[[]string](t, ctx, `(() => {
			const names = `+jsString(strings.Join(tests, " "))+`.split(' ');
			return [...document.querySelectorAll('#matrix .lk-on')].map(x => x.tagName === 'TH' ? 'test ' + x.querySelector('button.name').textContent : names[Number(x.dataset.rc.split(',')[1])]);
		})()`)
	}
	if got, want := outlined(entry(prices, calc)), []string{th(calc), th(parse), calc, parse}; !slices.Equal(got, want) {
		t.Errorf("with the pointer over calc's entry of prices, the page outlines %q, want calc's group alone, %q", got, want)
	}
	if got, want := outlined(entry(prices, resolve)), []string{th(format), th(resolve), format, resolve}; !slices.Equal(got, want) {
		t.Errorf("with the pointer over resolve's entry of prices, the page outlines %q, want resolve's group alone, %q", got, want)
	}
	for _, test := range []string{calc, format} {
		eval[bool](t, ctx, `(`+headerJS(names[test])+`.querySelector('.crosscheck button.name').click(), true)`)
		got := eval[map[string]string](t, ctx, `Object.fromEntries([...document.querySelectorAll('#pop dt')].map(dt => [dt.textContent, dt.nextElementSibling.textContent]))`)
		want := map[string]string{"patterns": "*-twin, *", "tests": map[string]string{calc: fmt.Sprintf("%s, %s", calc, parse), format: fmt.Sprintf("%s, %s", format, resolve)}[test]}
		if got["patterns"] != want["patterns"] || got["tests"] != want["tests"] {
			t.Errorf("the popover of the cross-check under %s's name says %q, want the patterns %q and the tests %q", test, got, want["patterns"], want["tests"])
		}
		eval[bool](t, ctx, `(document.getElementById('pop').hidePopover(), true)`)
	}
}

// TestCrossCheckSigns: a cross-check moves no test of the matrix. Each test a cross-check
// names has the cross-check under its name, with how many inputs have each
// standing, and a test two cross-checks name has both. In an input's row, the
// entry of each of a cross-check's tests carries the cross-check's sign for the
// input: = where the tests commit the same files, ≠ where a file differs,
// and ? where only some of them have a hypercase. So the signs show for tests
// in different test groups with other tests between them, for a cross-check of
// three tests, and in an entry that stands for several tests as one. An
// entry under a test of two cross-checks carries a sign for each that covers
// its row. An input's row shows the standing of its variants together,
// and each variant's row its own. A row a cross-check covers nothing of has no
// sign of it.
// Under the pointer, or with the keyboard's focus, an entry outlines the
// entries of its cross-checks' tests in its row and those tests' headers, one
// of its signs those of its cross-check alone, and a cross-check's line in a header
// the cross-check's tests and every entry with its sign. An entry's outline is
// in the color of its sign. Where the entry under the pointer is of two
// cross-checks, the second cross-check's entries and headers have a dashed line.
// The cross-check's name opens a popover that lists the inputs that differ,
// with the files, and those that are unpaired, with the test that has no
// hypercase. A hypercase's panel has one section, cross-checks, whether its test is of
// one cross-check or of several, with a line for each cross-check of its test that
// covers its input, where each other test of the cross-check opens its own
// hypercase of the input. The legend names the signs. A page with no cross-check
// has none of these.
func TestCrossCheckSigns(t *testing.T) {
	t.Parallel()
	_, m := serve(t, toy(t), "")
	const (
		divide = "step11/testdata/sheet/divide.txtar"
		loop   = "step11/testdata/sheet/loop.txtar"
		prices = "step11/testdata/sheet/prices.txtar"
		blank  = "step11/testdata/sheet/blank.txtar"
		stray  = "step11/testdata/sheet/stray.txtar"
	)
	ctx := tab(t)
	count := func(sel string) int {
		return eval[int](t, ctx, `document.querySelectorAll(`+jsString(sel)+`).length`)
	}
	legend := func() bool {
		return eval[bool](t, ctx, `[...document.querySelectorAll('#legend h4')].some(x => x.textContent === 'in the entries of a cross-check’s tests')`)
	}
	do(t, ctx, load(servePage(t, m)))
	if n := count(`#matrix .crosscheck`) + count(`#matrix .lk`) + count(`#matrix [data-lk]`); n != 0 || legend() {
		t.Errorf("a page with no cross-check has %d cross-check lines, signs and entries of a cross-check, and a legend group of the signs: %v; want none", n, legend())
	}

	// same is over two tests of different test groups, with three tests
	// between them. also is over three tests, one of which same names.
	imp, calc, parse, format, resolve, evaluate := goTest("import"), goTest("calc"), goTest("parse"), goTest("format"), goTest("resolve"), goTest("evaluate")
	// The matrix's headers name the tests, each in Go alone.
	names := map[string]string{imp: "import", calc: "calc", parse: "parse", format: "format", resolve: "resolve", evaluate: "evaluate"}
	th := func(test string) string { return fmt.Sprintf("test %s", names[test]) }
	tests := slices.Clone(m.Matrix.Tests)
	if want := []string{imp, calc, parse, format, resolve, evaluate}; !slices.Equal(tests, want) {
		t.Fatalf("the matrix's tests are %q, want %q", tests, want)
	}
	looped := fmt.Sprintf("sheet/divide/%s", archive.PerturbationID("looped", lang.Go))
	m.CrossChecks = []view.CrossCheck{
		{
			Name: "same", Description: view.Text{{Text: "calc and evaluate commit the same files."}}, Package: "step11",
			Tests: []string{"evaluate", "calc"}, Files: []string{},
			Groups: []view.CrossCheckGroup{{Tests: []string{evaluate, calc}, Inputs: []view.CrossCheckInput{
				{Inputs: []string{"sheet/blank", "sheet/blank"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{"sheet/divide", "sheet/divide"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{looped, looped}, Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{"sheet/loop", "sheet/loop"}, Standing: "unpaired", Detail: []string{evaluate}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			}}},
		},
		{
			Name: "also", Description: view.Text{{Text: "calc, format and resolve print the same values."}}, Package: "step11",
			Tests: []string{"calc", "format", "resolve"}, Files: []string{"values.txt"},
			Groups: []view.CrossCheckGroup{{Tests: []string{calc, format, resolve}, Inputs: []view.CrossCheckInput{
				{Inputs: []string{"sheet/divide", "sheet/divide", "sheet/divide"}, Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{"sheet/prices", "sheet/prices", "sheet/prices"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			}}},
		},
	}
	m.Matrix = view.NewMatrix(m)
	if !slices.Equal(m.Matrix.Tests, tests) {
		t.Fatalf("with the cross-checks, the matrix's tests are %q, want them as they were, %q", m.Matrix.Tests, tests)
	}
	do(t, ctx, load(servePage(t, m)))

	// Each test's header has its cross-checks, and no other's.
	lines := eval[map[string][]string](t, ctx, `Object.fromEntries([...document.querySelectorAll('#matrix th.test')].map(th => [th.querySelector('button.name').textContent, [...th.querySelectorAll('.crosscheck')].map(x => x.textContent)]))`)
	const same, also = "cross-check same = 2 ≠ 1 ? 1", "cross-check also = 1 ≠ 1"
	for test, want := range map[string][]string{imp: {}, calc: {same, also}, parse: {}, format: {also}, resolve: {also}, evaluate: {same}} {
		if got := lines[names[test]]; !slices.Equal(got, want) {
			t.Errorf("under %s's name, the cross-checks are %q, want %q", test, got, want)
		}
	}
	if !legend() {
		t.Error("the legend has no group of a cross-check's signs")
	}

	// rowJS finds the row of an input, or the nth row after it, and
	// under finds the row's entry that stands under a test, which may
	// stand under the tests beside it too.
	rowJS := func(archive string, n int) string {
		pop, _ := json.Marshal([]string{"input", archive})
		return `(() => {
			let tr = document.querySelector(` + jsString(`#matrix tr:has(th.rh button.name[data-pop='`+string(pop)+`'])`) + `);
			for (let n = 0; tr && n < ` + strconv.Itoa(n) + `; n++) tr = tr.nextElementSibling;
			return tr;
		})()`
	}
	const under = `((tr, j) => [...tr.querySelectorAll('td.c')].find(td => { const c = Number(td.dataset.rc.split(',')[1]); return c <= j && j < c + td.colSpan; }))`
	at := func(test string) string { return strconv.Itoa(slices.Index(tests, test)) }
	// signs is the signs of each test's entry in a row, in the matrix's
	// order, the tests of one entry joined by a +. It leaves out import,
	// which reaches no input of these rows, so its entry stands for all
	// of them and starts in the first.
	signs := func(archive string, n int) string {
		return eval[string](t, ctx, `(() => {
			const tr = `+rowJS(archive, n)+`;
			if (!tr) return 'no row';
			const names = `+jsString(strings.Join(tests, " "))+`.split(' ');
			return [...tr.querySelectorAll('td.c')].filter(td => td.dataset.rc.split(',')[1] !== '0').map(td => {
				const c = Number(td.dataset.rc.split(',')[1]);
				return names.slice(c, c + td.colSpan).join('+') + ':' + [...td.querySelectorAll('.lks > .lk')].map(x => x.textContent).join('');
			}).join(' ');
		})()`)
	}
	// open opens an input's variants with a click in the page's script, as
	// point points with a mouseover in it. A click of Chrome's pointer
	// would leave the pointer over the button, and when Chrome next
	// updates what is under the pointer, at a time of its own, the page
	// gets a mouseover of the button, which takes away the outline that
	// point or a focus has just made.
	open := func(archive string) {
		k, _ := json.Marshal(archive)
		eval[bool](t, ctx, `(document.querySelector(`+jsString(`#matrix button[data-act="vo"][data-k='`+string(k)+`']`)+`).click(), true)`)
	}
	for _, tt := range []struct {
		what, archive string
		row           int
		want          string
	}{
		{"an input with a variant that differs under one cross-check, and that differs under the other", divide, 0, fmt.Sprintf("%s:≠≠ %s: %s:≠ %s:≠ %s:≠", calc, parse, format, resolve, evaluate)},
		{"an input that is unpaired", loop, 0, fmt.Sprintf("%s:? %s: %s: %s: %s:?", calc, parse, format, resolve, evaluate)},
		{"an input that one cross-check covers", prices, 0, fmt.Sprintf("%s:= %s: %s:= %s:= %s:", calc, parse, format, resolve, evaluate)},
		{"an input whose entries under three tests show as one", blank, 0, fmt.Sprintf("%s:= %s: %s+%s+%s:=", calc, parse, format, resolve, evaluate)},
		{"an input no cross-check covers", stray, 0, fmt.Sprintf("%s: %s: %s+%s+%s:", calc, parse, format, resolve, evaluate)},
	} {
		if got := signs(tt.archive, tt.row); got != tt.want {
			t.Errorf("%s: the signs are %q, want %q", tt.what, got, tt.want)
		}
	}
	open(divide)
	for _, tt := range []struct {
		what string
		row  int
		want string
	}{
		{"the input's row, over its variants", 0, fmt.Sprintf("%s:≠≠ %s: %s:≠ %s:≠ %s:≠", calc, parse, format, resolve, evaluate)},
		{"the base, which agrees under one cross-check and differs under the other", 1, fmt.Sprintf("%s:=≠ %s: %s:≠ %s:≠ %s:=", calc, parse, format, resolve, evaluate)},
		{"the variant that differs", 2, fmt.Sprintf("%s:≠ %s: %s: %s: %s:≠", calc, parse, format, resolve, evaluate)},
		{"a variant no cross-check covers", 3, fmt.Sprintf("%s: %s: %s: %s: %s:", calc, parse, format, resolve, evaluate)},
	} {
		if got := signs(divide, tt.row); got != tt.want {
			t.Errorf("%s: the signs are %q, want %q", tt.what, got, tt.want)
		}
	}

	// outlined is what the page outlines: each test's header, and each
	// entry by its row and the first test it stands under, with the
	// standing whose color it is outlined in. A dashed line is said.
	outlined := func() []string {
		return eval[[]string](t, ctx, `(() => {
			const names = `+jsString(strings.Join(tests, " "))+`.split(' ');
			const line = x => x.classList.contains('lk-n1') ? ' dashed' : x.classList.contains('lk-n2') ? ' dotted' : '';
			const standing = x => ['agrees', 'differs', 'unpaired'].filter(st => x.classList.contains('lk-on-' + st)).join('+');
			const row = tr => { const th = tr.querySelector('th.rh'), name = th.querySelector('button.name'); return (name ? name.textContent : [...th.childNodes].filter(n => !(n.classList && n.classList.contains('vp'))).map(n => n.textContent).join('')).trim().replace(/\s+/g, ' '); };
			return [...document.querySelectorAll('#matrix .lk-on')].map(x => x.tagName === 'TH' ? 'test ' + x.querySelector('button.name').textContent + line(x)
				: row(x.parentElement) + ' × ' + names[Number(x.dataset.rc.split(',')[1])] + ' ' + standing(x) + line(x));
		})()`)
	}
	cell := func(row, test, how string) string { return fmt.Sprintf("%s × %s %s", row, test, how) }
	point := func(what, js string, want []string) {
		t.Helper()
		eval[bool](t, ctx, `(`+js+`).dispatchEvent(new MouseEvent('mouseover', {bubbles: true}))`)
		if got := outlined(); !slices.Equal(got, want) {
			t.Errorf("with the pointer over %s, the page outlines %q, want %q", what, got, want)
		}
	}
	entry := func(archive string, n int, test string) string {
		return under + `(` + rowJS(archive, n) + `, ` + at(test) + `)`
	}
	point("calc's entry of loop, which one cross-check covers", entry(loop, 0, calc),
		[]string{th(calc), th(evaluate), cell("loop", calc, "unpaired"), cell("loop", evaluate, "unpaired")})
	point("the corner, which is of no cross-check", `document.querySelector('#matrix th.corner')`, []string{})
	point("calc's entry of divide, which both cross-checks cover", entry(divide, 0, calc),
		[]string{th(calc), th(format) + " dashed", th(resolve) + " dashed", th(evaluate), cell("divide", calc, "differs"), cell("divide", format, "differs dashed"), cell("divide", resolve, "differs dashed"), cell("divide", evaluate, "differs")})
	point("the second sign of calc's entry of divide", entry(divide, 0, calc)+`.querySelectorAll('.lk')[1]`,
		[]string{th(calc) + " dashed", th(format) + " dashed", th(resolve) + " dashed", cell("divide", calc, "differs dashed"), cell("divide", format, "differs dashed"), cell("divide", resolve, "differs dashed")})
	point("calc's entry of divide's base, which agrees under one cross-check and differs under the other", entry(divide, 1, calc),
		[]string{th(calc), th(format) + " dashed", th(resolve) + " dashed", th(evaluate), cell("base", calc, "agrees"), cell("base", format, "differs dashed"), cell("base", resolve, "differs dashed"), cell("base", evaluate, "agrees")})
	// The outline is drawn as its classes say: in the color of the
	// entry's sign, and dashed for the second cross-check.
	if got, want := eval[[]bool](t, ctx, `(() => {
		const css = (x, p) => getComputedStyle(x)[p];
		const calc = `+entry(divide, 1, calc)+`, format = `+entry(divide, 1, format)+`;
		return [css(calc, 'outlineColor') === css(calc.querySelector('.lk-agrees'), 'color'), css(calc, 'outlineStyle') === 'solid',
			css(format, 'outlineColor') === css(format.querySelector('.lk-differs'), 'color'), css(format, 'outlineStyle') === 'dashed'];
	})()`), []bool{true, true, true, true}; !slices.Equal(got, want) {
		t.Errorf("calc's entry of the base is outlined in its sign's color with a solid line, and format's in its sign's color with a dashed line: %v, want %v", got, want)
	}
	point("the entry of blank under three tests", entry(blank, 0, evaluate),
		[]string{th(calc), th(evaluate), cell("blank", calc, "agrees"), cell("blank", format, "agrees")})
	point("the corner", `document.querySelector('#matrix th.corner')`, []string{})
	eval[bool](t, ctx, `(`+entry(loop, 0, evaluate)+`.focus(), true)`)
	if got, want := outlined(), []string{th(calc), th(evaluate), cell("loop", calc, "unpaired"), cell("loop", evaluate, "unpaired")}; !slices.Equal(got, want) {
		t.Errorf("with the keyboard's focus on evaluate's entry of loop, the page outlines %q, want %q", got, want)
	}
	eval[bool](t, ctx, `document.querySelector('#matrix th.test[data-lk="0"] .crosscheck').dispatchEvent(new MouseEvent('mouseover', {bubbles: true}))`)
	if got, want := eval[[]int](t, ctx, `[document.querySelectorAll('#matrix th.lk-on').length, document.querySelectorAll('#matrix td.lk-on').length, document.querySelectorAll('#matrix td[data-lk~="0"]').length, document.querySelectorAll('#matrix td[data-lk="1"].lk-on').length]`), []int{2, 0, 0, 0}; got[0] != want[0] || got[1] == 0 || got[1] != got[2] || got[3] != 0 {
		t.Errorf("with the pointer over the cross-check under evaluate's name, the page outlines %d headers and %d entries, %d of them of the other cross-check alone, of %d entries with the cross-check's sign; want its two tests' headers and every entry with its sign", got[0], got[1], got[3], got[2])
	}

	// The cross-check's name opens its popover.
	do(t, ctx, chromedp.Click(`#matrix th.test[data-lk="0"] .crosscheck button.name`))
	got := eval[[]string](t, ctx, `[...document.querySelectorAll('#pop h3, #pop ul.drill li')].map(x => x.textContent)`)
	want := []string{"same cross-check", fmt.Sprintf("≠ %s in values.txt%s %s", looped, evaluate, calc), fmt.Sprintf("? sheet/loop no hypercase under %s", evaluate)}
	if !slices.Equal(got, want) {
		t.Errorf("the cross-check's popover lists %q, want %q", got, want)
	}
	eval[bool](t, ctx, `(document.getElementById('pop').hidePopover(), true)`)

	// The base's hypercase under calc has one section of cross-checks, with a line
	// for each, and evaluate's name in the first opens evaluate's hypercase of
	// the base, whose section has its one cross-check.
	crossCheckLines := func() []string {
		return eval[[]string](t, ctx, `[...document.querySelectorAll('#hypercase .chead .dim')].filter(x => /^cross-checks?$/.test(x.querySelector('.lab').textContent)).flatMap(x => ['section ' + x.querySelector('.lab').textContent, ...[...x.querySelectorAll('.val .cl')].map(c => c.textContent)])`)
	}
	eval[bool](t, ctx, `(`+entry(divide, 1, calc)+`.click(), true)`)
	if got, want := crossCheckLines(), []string{"section cross-checks", fmt.Sprintf("= same the same files as %s", evaluate), fmt.Sprintf("≠ also values.txt differs among this test and %s, %s", format, resolve)}; !slices.Equal(got, want) {
		t.Errorf("the panel of calc's hypercase of the base has the cross-check lines %q, want %q", got, want)
	}
	do(t, ctx, chromedp.Click(`#hypercase .chead .dim .val button.link[data-open]`))
	if got, want := crossCheckLines(), []string{"section cross-checks", fmt.Sprintf("= same the same files as %s", calc)}; !slices.Equal(got, want) {
		t.Errorf("after a click on evaluate in the cross-check's line, the panel has the cross-check lines %q, want those of evaluate's hypercase, %q", got, want)
	}
}

// failures is a testing.TB that records what fails it, and goes on.
type failures struct {
	testing.TB
	errors, fatals []string
}

func (f *failures) Errorf(format string, args ...any) {
	f.errors = append(f.errors, fmt.Sprintf(format, args...))
}

func (f *failures) Fatalf(format string, args ...any) {
	f.fatals = append(f.fatals, fmt.Sprintf(format, args...))
}

// TestUntil: until's wait still runs on a page that draws no frames, to
// a script that comes true only on its fourth evaluation; its script sees
// the page's ok, not the loop's own name for the script, and can end in a
// // comment; and a script that throws fails the test, which goes on, with
// the script and its error, and until reports false.
func TestUntil(t *testing.T) {
	t.Parallel()
	t.Run("no frames", func(t *testing.T) {
		ctx := tab(t)
		eval[bool](t, ctx, `window.requestAnimationFrame = () => 0, true`)
		if err := within(ctx, `(globalThis.evaluations = (globalThis.evaluations || 0) + 1) === 4`); err != nil {
			t.Errorf("on a page that draws no frames, within of a script true on its fourth evaluation erred: %v", err)
		}
		if n := eval[int](t, ctx, `globalThis.evaluations`); n != 4 {
			t.Errorf("within evaluated the script %d times, want 4: it stops once the script is true", n)
		}
	})
	t.Run("names", func(t *testing.T) {
		ctx := tab(t)
		eval[bool](t, ctx, `(globalThis.ok = 7, true)`)
		if err := within(ctx, `(globalThis.seen = typeof ok, true)`); err != nil {
			t.Errorf("within of a script that reads ok erred: %v", err)
		}
		if seen := eval[string](t, ctx, `globalThis.seen`); seen != "number" {
			t.Errorf("the script sees ok as a %s, want the page's, a number, and not the loop's own ok", seen)
		}
		if err := within(ctx, `true // the script's own comment`); err != nil {
			t.Errorf("within of a script that ends in a // comment erred: %v", err)
		}
	})
	t.Run("throws", func(t *testing.T) {
		ctx := tab(t)
		const js = `(() => { throw new Error('no such state'); })()`
		f := &failures{TB: t}
		if until(f, ctx, js) {
			t.Errorf("until of a script that throws reports true, want false")
		}
		if len(f.fatals) != 0 || len(f.errors) != 1 || !strings.Contains(f.errors[0], js) || !strings.Contains(f.errors[0], "no such state") {
			t.Errorf("until of a script that throws fails the test with errors %q and fatal errors %q; want one error, with the script and its error, and no fatal one", f.errors, f.fatals)
		}
	})
}

// TestStageKinds: a file morphism's stage tells its product's files from
// its outputs where it has both: a file it lost since the base is drawn in
// its group, and a later file's sources are named as the product's or an
// output. Here csv/prices × import wrote error.txt, an output import
// declares, at both revisions, and the base's product also had sheet/D1.
func TestStageKinds(t *testing.T) {
	t.Parallel()
	const prices = "step11/testdata/csv/prices.txtar"
	g := toy(t)
	data := merged(t, g, prices)
	wrote := strings.Replace(string(data), "-- out/import/go/inputs --\n", "-- out/import/go/error.txt --\nno such line\n-- out/import/go/inputs --\nerror.txt\n  in/csv/prices.csv:1-1\n", 1)
	d1 := strings.Replace(strings.Replace(wrote, "-- out/calc/go/inputs --\n", "-- via/import/go/sheet/D1 --\n7\n-- out/calc/go/inputs --\n", 1),
		"-- out/import/go/outcome --\n", "via/import/go/sheet/D1\n  in/csv/prices.csv:1-1\n-- out/import/go/outcome --\n", 1)
	if wrote == string(data) || d1 == wrote {
		t.Fatalf("%s has no inputs of import's hypercase, or no section after its product, to change", prices)
	}
	write(t, g, map[string]string{prices: d1})
	g.Commit("import's product has D1")
	write(t, g, map[string]string{prices: wrote})
	page, m := serve(t, g, "HEAD")
	if len(m.Problems) > 0 {
		t.Fatalf("the corpus has problems %+v", m.Problems)
	}
	ctx := tab(t)
	do(t, ctx, load(link(page, hypercaseOf(t, rowOf(t, m, "csv/prices"), "import").Address, "", "")))
	const pane = `[...document.querySelectorAll('#hypercase [data-pane="r"] .sgroup, #hypercase [data-pane="r"] details.sf > summary > code')].map(e => e.textContent)`
	if got, want := eval[[]string](t, ctx, pane), []string{"product", "sheet/A1", "sheet/B1", "sheet/C1", "sheet/D1", "outputs", "error.txt"}; !slices.Equal(got, want) {
		t.Errorf("%s's morphism's stage lists %q, since before, want %q", address("csv/prices", "import"), got, want)
	}
	// format's formulas.txt comes from import's sheet/C1, and meets its
	// error.txt at the input.
	do(t, ctx, load(link(page, hypercaseOf(t, rowOf(t, m, "csv/prices"), "format").Address, outStage("import"), outStage("format"))))
	from := eval[[]string](t, ctx, `[...document.querySelectorAll('#hypercase [data-pane="r"] details.sf .from')].map(e => e.textContent.trim().replace(/\s+/g, ' ') + ' | ' + e.title)`)
	if want := []string{"◂ 2 files | comes from the product’s sheet/C1 (whole), the output error.txt (where both come from in)"}; !slices.Equal(from, want) {
		t.Errorf("format's formulas.txt says where it comes from as %q, want %q", from, want)
	}
}

// TestStageKindsLost: a later file's sources are named as the pane of
// their stage names its files: where a file morphism's stage has only its
// product's files, but its pane groups them apart from an output it lost
// since the base, a source of its product is named as the product's. Here
// csv/prices × import wrote error.txt, an output import declares, at the
// base and not since, and format's formulas.txt comes from the whole of
// import's sheet/C1.
func TestStageKindsLost(t *testing.T) {
	t.Parallel()
	const prices = "step11/testdata/csv/prices.txtar"
	g := toy(t)
	data := merged(t, g, prices)
	wrote := strings.Replace(string(data), "-- out/import/go/inputs --\n", "-- out/import/go/error.txt --\nno such line\n-- out/import/go/inputs --\nerror.txt\n  in/csv/prices.csv:1-1\n", 1)
	if wrote == string(data) {
		t.Fatalf("%s has no inputs of import's hypercase to put error.txt in", prices)
	}
	write(t, g, map[string]string{prices: wrote})
	g.Commit("import wrote error.txt")
	write(t, g, map[string]string{prices: string(data)})
	page, m := serve(t, g, "HEAD")
	if len(m.Problems) > 0 {
		t.Fatalf("the corpus has problems %+v", m.Problems)
	}
	ctx := tab(t)
	do(t, ctx, load(link(page, hypercaseOf(t, rowOf(t, m, "csv/prices"), "format").Address, outStage("import"), outStage("format"))))
	const pane = `[...document.querySelectorAll('#hypercase [data-pane="l"] .sgroup, #hypercase [data-pane="l"] details.sf > summary > code')].map(e => e.textContent)`
	if got, want := eval[[]string](t, ctx, pane), []string{"product", "sheet/A1", "sheet/B1", "sheet/C1", "outputs", "error.txt"}; !slices.Equal(got, want) {
		t.Fatalf("import's stage, on the left, lists %q, since before, want %q", got, want)
	}
	from := eval[[]string](t, ctx, `[...document.querySelectorAll('#hypercase [data-pane="r"] details.sf .from')].map(e => e.textContent.trim().replace(/\s+/g, ' ') + ' | ' + e.title)`)
	if want := []string{"◂ C1 product | comes from the product’s sheet/C1 (whole)"}; !slices.Equal(from, want) {
		t.Errorf("format's formulas.txt says where it comes from as %q, want %q", from, want)
	}
}

// TestStageWords: the rail names each stage's kind with the code's
// words: a file morphism's, one stage with its product and its hypercase's
// outputs, a value morphism's, and a test's. The pane of a file
// morphism's stage names its product's files and its outputs, each group
// above its first file. A stopped hypercase says where the input stopped.
func TestStageWords(t *testing.T) {
	t.Parallel()
	const rail = `[...document.querySelectorAll('#hypercase .rail button.node')].map(b => [b.title, b.querySelector('.fw').textContent])`
	open := func(ctx context.Context, page string, m *view.Model, input, test string) {
		t.Helper()
		c := hypercaseOf(t, rowOf(t, m, input), test)
		do(t, ctx, load(link(page, c.Address, "", "")))
		if !shown(t, ctx).Open {
			t.Fatalf("%s opens no panel", c.Address)
		}
	}
	ctx := tab(t)
	page, m := serve(t, toy(t), "")
	for _, tt := range []struct {
		input, test string
		want        [][2]string
	}{
		{"csv/prices", "evaluate", [][2]string{{"in", "input"}, {outStage("import"), "file morphism"}, {outStage("parse"), "value morphism"}, {outStage("resolve"), "value morphism"}, {outStage("evaluate"), "test"}}},
		{"csv/prices", "import", [][2]string{{"in", "input"}, {outStage("import"), "file morphism"}}},
	} {
		open(ctx, page, m, tt.input, tt.test)
		if got := eval[[][2]string](t, ctx, rail); !slices.Equal(got, tt.want) {
			t.Errorf("%s's rail names its stages %q, want %q", address(tt.input, tt.test), got, tt.want)
		}
	}
	// csv/prices × import opens at its input and its morphism's stage,
	// whose files are all its product's, so it names no group.
	const pane = `[...document.querySelectorAll('#hypercase [data-pane="r"] .sgroup, #hypercase [data-pane="r"] details.sf > summary > code')].map(e => e.textContent)`
	if got, want := eval[[]string](t, ctx, pane), []string{"sheet/A1", "sheet/B1", "sheet/C1"}; !slices.Equal(got, want) {
		t.Errorf("%s's morphism's stage lists %q, want %q", address("csv/prices", "import"), got, want)
	}
	// Here csv/prices × import also wrote error.txt, an output import
	// declares.
	g := toy(t)
	const prices = "step11/testdata/csv/prices.txtar"
	data := merged(t, g, prices)
	wrote := strings.Replace(string(data), "-- out/import/go/inputs --\n", "-- out/import/go/error.txt --\nno such line\n-- out/import/go/inputs --\nerror.txt\n  in/csv/prices.csv:1-1\n", 1)
	if wrote == string(data) {
		t.Fatalf("%s has no inputs of import's hypercase to put error.txt in", prices)
	}
	write(t, g, map[string]string{prices: wrote})
	page, m = serve(t, g, "")
	if len(m.Problems) > 0 {
		t.Fatalf("the corpus has problems %+v", m.Problems)
	}
	open(ctx, page, m, "csv/prices", "import")
	if got, want := eval[[]string](t, ctx, pane), []string{"product", "sheet/A1", "sheet/B1", "sheet/C1", "outputs", "error.txt"}; !slices.Equal(got, want) {
		t.Errorf("%s's morphism's stage lists %q, want %q", address("csv/prices", "import"), got, want)
	}

	// Here a gap marks csv/wrapped#evaluate/go, a stopped hypercase, so that the
	// panel shows it.
	g = toy(t)
	const wrapped = "step11/testdata/csv/wrapped.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(wrapped)))
	if err != nil {
		t.Fatal(err)
	}
	marked := strings.Replace(string(data), "-- flaws --\n", "-- gaps --\nevaluate/go Stopped at parse. Waits on sheets#1.\n-- flaws --\n", 1)
	if marked == string(data) {
		t.Fatalf("%s has no flaws section to put the gap before", wrapped)
	}
	g.Write(map[string]string{wrapped: marked})
	page, m = serve(t, g, "")
	open(ctx, page, m, "csv/wrapped", "evaluate")
	outcome := eval[string](t, ctx, `(() => { const d = [...document.querySelectorAll('#hypercase .dim')].find(x => x.querySelector('.lab').textContent === 'outcome'); return d ? d.querySelector('.val').textContent : ''; })()`)
	if want := "stopped at parse, so it ran nothing"; !strings.HasPrefix(outcome, want) {
		t.Errorf("%s's outcome reads %q, want it to start %q", address("csv/wrapped", "evaluate"), outcome, want)
	}
}

// TestTypeNames: the matrix names a row group by its type node: a node of
// one language by its type as the language spells it, and a node of more
// than one language by each language's spelling, with the language. The
// group's title gives the node's type in each language by its full path, a
// line each. Here the model's sheet node is given a Rust type too.
func TestTypeNames(t *testing.T) {
	t.Parallel()
	_, m := serve(t, toy(t), "")
	const pkg = "github.com/sdboyer/hypercase/walkthrough/sheets/step11/sheetcorpus."
	i := slices.IndexFunc(m.Types, func(ty view.Type) bool { return ty.Corpus == "sheet" && !ty.Raw })
	if i < 0 {
		t.Fatalf("the model has no type node of sheet: %+v", m.Types)
	}
	m.Types[i].Types = append(m.Types[i].Types, view.LangType{Lang: "rust", Spelling: "sheetcorpus::Sheet", Path: "sheets::sheetcorpus::Sheet"})
	ctx := tab(t)
	do(t, ctx, load(servePage(t, m)))
	type group struct {
		Name  string `json:"name"`
		Title string `json:"title"`
	}
	got := eval[[]group](t, ctx, `[...document.querySelectorAll('#matrix th.rh.grp')].map(th => ({name: th.querySelector('.tname').textContent, title: th.title}))`)
	want := []group{
		{"sheetcorpus.CSV", "go: " + pkg + "CSV"},
		{"sheetcorpus.Sheet go sheetcorpus::Sheet rust", "go: " + pkg + "Sheet\nrust: sheets::sheetcorpus::Sheet"},
	}
	if !slices.Equal(got, want) {
		t.Errorf("the matrix's row groups are %+v, want %+v", got, want)
	}
}

// rustTest is the test named name, in Rust, as the model and the page
// write it.
func rustTest(name string) string { return archive.NewTestID(name, rust).String() }

// The archives of langsToy that its tests read, by their paths in its
// repository.
const (
	langsPrices   = langsAt + "/testdata/sheet/prices.txtar"
	langsNegative = langsAt + "/testdata/sheet/negative.txtar"
	langsTwice    = langsAt + "/testdata/sheet/twice.txtar"
)

// rewrite sets sections of the archive at p, a slash path in g, merged
// with its files in every harness directory, each to its data, and writes
// the archive back as write does. It fails where the archive has no such
// section, so a toy that changes fails the test that edits it, and doesn't
// pass by editing nothing.
func rewrite(t *testing.T, g *gittest.Repo, p string, sections map[string]string) {
	t.Helper()
	a := archive.Parse(merged(t, g, p))
	for name, d := range sections {
		i := slices.IndexFunc(a.Sections, func(s archive.Section) bool { return s.Name == name })
		if i < 0 {
			t.Fatalf("%s has no section %s", p, name)
		}
		a.Sections[i].Data = []byte(d)
	}
	write(t, g, map[string]string{p: string(a.Format())})
}

// withMatrix is a page's URL with a hash that gives the matrix's state,
// as the page writes it.
func withMatrix(page string, state map[string]any) string {
	data, err := json.Marshal(state)
	if err != nil {
		panic(err)
	}
	return page + "#m=" + url.QueryEscape(string(data))
}

// grid reads the matrix a tab shows. It names each entry's tests by the
// headers of the tests the matrix shows, in its order, as long as no
// test's variants are open, and finds a row by an input's archive and how
// many rows after the input's own row it is.
type grid struct {
	t   *testing.T
	ctx context.Context
}

// namesJS is a script whose value is the names of the tests the matrix
// shows, in its order.
const namesJS = `[...document.querySelectorAll('#matrix th.test')].map(th => th.querySelector('button.name').textContent)`

// headerJS is a script whose value is the header of the test the matrix
// shows by a name.
func headerJS(test string) string {
	return `[...document.querySelectorAll('#matrix th.test')].find(th => th.querySelector('button.name').textContent === ` + jsString(test) + `)`
}

// rowJS is a script whose value is the nth row after an input's row, by
// its archive, or null.
func (grid) rowJS(archive string, n int) string {
	pop, _ := json.Marshal([]string{"input", archive})
	return `(() => {
		let tr = document.querySelector(` + jsString(`#matrix tr:has(th.rh button.name[data-pop='`+string(pop)+`'])`) + `);
		for (let n = 0; tr && n < ` + strconv.Itoa(n) + `; n++) tr = tr.nextElementSibling;
		return tr;
	})()`
}

// entryJS is a script whose value is the entry of a row that stands under
// a test, which may stand under the tests beside it too.
func (x grid) entryJS(archive string, n int, test string) string {
	return `((tr, j) => [...tr.querySelectorAll('td.c')].find(td => { const c = Number(td.dataset.rc.split(',')[1]); return c <= j && j < c + td.colSpan; }))(` + x.rowJS(archive, n) + `, (` + namesJS + `).indexOf(` + jsString(test) + `))`
}

// load opens a URL of the page in the tab, as load does, and waits until
// the page's script has drawn the matrix, as it does when the page loads,
// with the modal where the URL opens a hypercase, so that what the test reads
// next is of the page the URL loaded.
func (x grid) load(u string) {
	x.t.Helper()
	do(x.t, x.ctx, load(u), chromedp.WaitReady(`#matrix table`))
}

// tests are the names of the tests the matrix shows, in its order.
func (x grid) tests() []string { return eval[[]string](x.t, x.ctx, namesJS) }

// lines are the cross-check lines under each test's name.
func (x grid) lines() map[string][]string {
	return eval[map[string][]string](x.t, x.ctx, `Object.fromEntries([...document.querySelectorAll('#matrix th.test')].map(th => [th.querySelector('button.name').textContent, [...th.querySelectorAll('.crosscheck')].map(x => x.textContent)]))`)
}

// signs are the signs of each entry of a row, in the matrix's order, each
// after the names of the tests it stands under, joined by a +. An entry
// that shows each language's hypercase apart gives each language's line, in
// brackets, with the signs on it, before the entry's own.
func (x grid) signs(archive string, n int) string {
	return eval[string](x.t, x.ctx, `(() => {
		const tr = `+x.rowJS(archive, n)+`;
		if (!tr) return 'no row';
		const names = `+namesJS+`;
		const lks = e => [...e.querySelectorAll(':scope > .lks > .lk, :scope > .lkw > .lks > .lk')].map(x => x.textContent).join('');
		return [...tr.querySelectorAll('td.c')].map(td => {
			const c = Number(td.dataset.rc.split(',')[1]);
			const sides = [...td.querySelectorAll('.side')].map(s => s.firstElementChild.textContent + ':' + lks(s));
			return (names.slice(c, c + td.colSpan).join('+') || 'fold') + ':' + (sides.length ? '[' + sides.join(' ') + ']' : '') + lks(td);
		}).join(' ');
	})()`)
}

// sides are the lines of the entry of a row under a test, where the entry
// shows each language's hypercase apart, each as its words read.
func (x grid) sides(archive string, n int, test string) []string {
	return eval[[]string](x.t, x.ctx, `[...(`+x.entryJS(archive, n, test)+`).querySelectorAll('.side')].map(s => s.textContent.trim().replace(/\s+/g, ' '))`)
}

// outlined is what the page outlines: each test's header, and each entry
// by its row and the first test it stands under, with the standing whose
// color it is outlined in. A dashed or dotted line is said.
func (x grid) outlined() []string {
	return eval[[]string](x.t, x.ctx, `(() => {
		const names = `+namesJS+`;
		const line = x => x.classList.contains('lk-n1') ? ' dashed' : x.classList.contains('lk-n2') ? ' dotted' : '';
		const standing = x => ['agrees', 'differs', 'unpaired'].filter(st => x.classList.contains('lk-on-' + st)).join('+');
		const row = tr => { const th = tr.querySelector('th.rh'), name = th.querySelector('button.name'); return (name ? name.textContent : [...th.childNodes].filter(n => !(n.classList && n.classList.contains('vp'))).map(n => n.textContent).join('')).trim().replace(/\s+/g, ' '); };
		return [...document.querySelectorAll('#matrix .lk-on')].map(x => x.tagName === 'TH' ? 'test ' + x.querySelector('button.name').textContent + line(x)
			: row(x.parentElement) + ' × ' + names[Number(x.dataset.rc.split(',')[1])] + ' ' + standing(x) + line(x));
	})()`)
}

// point points at what a script gives, and returns what the page
// outlines.
func (x grid) point(js string) []string {
	eval[bool](x.t, x.ctx, `(`+js+`).dispatchEvent(new MouseEvent('mouseover', {bubbles: true}))`)
	return x.outlined()
}

// pop opens the popover of the cross-check under a test's name, the nth
// line there, and returns what it says: its heading, its lead, each term
// with what it says, and each list's heading and items.
func (x grid) pop(test string, n int) []string {
	eval[bool](x.t, x.ctx, `(`+headerJS(test)+`.querySelectorAll('.crosscheck button.name')[`+strconv.Itoa(n)+`].click(), true)`)
	return eval[[]string](x.t, x.ctx, `[...document.querySelectorAll('#pop h3, #pop p.what, #pop dt, #pop h4, #pop ul.drill li')].map(x => x.tagName === 'DT' ? x.textContent + ': ' + x.nextElementSibling.textContent : x.textContent)`)
}

// crossCheckLines are the lines of the hypercase modal's section of
// cross-checks, after the section's name.
func (x grid) crossCheckLines() []string {
	return eval[[]string](x.t, x.ctx, `[...document.querySelectorAll('#hypercase .chead .dim')].filter(x => /^cross-checks?$/.test(x.querySelector('.lab').textContent)).flatMap(x => ['section ' + x.querySelector('.lab').textContent, ...[...x.querySelectorAll('.val .cl')].map(c => c.textContent)])`)
}

// rustLoopWorded edits langsToy's repository g so that Rust words the
// cycle on prices's looped variant otherwise, in both its evaluating
// tests: so the built-in cross-checks of evaluate and evaluate-iterative
// differ on the variants the two languages' looped make of prices, in
// error.txt, and evaluators-agree, which each language registers of its own
// tests, still agrees in each.
func rustLoopWorded(t *testing.T, g *gittest.Repo) {
	t.Helper()
	looped := archive.PerturbationID("looped", rust)
	rewrite(t, g, langsPrices, map[string]string{
		looped.Out(archive.NewTestID("evaluate", rust), "error.txt").String():           "A1 -> A1: loop\n",
		looped.Out(archive.NewTestID("evaluate-iterative", rust), "error.txt").String(): "A1 -> A1: loop\n",
	})
}

// TestBuiltInCrossCheck: where two languages run a test of one name over
// a corpus, here the sheets toy's step 11 in Go and in Rust, as one
// corpus, the matrix shows one test of the name, and hypercase's built-in
// cross-check of its languages as it shows a registered one: under the
// test's name, a line names it, marked built in, with how many inputs have
// each standing. A test whose languages each register a cross-check, as
// evaluate's do evaluators-agree, has a line for each, which names its
// language. Where the languages' hypercases differ, the entry shows each
// language's line, with the signs of the cross-checks that language
// registers, and the built-in cross-check's sign; where they agree, the
// entry shows once, with one sign for the cross-checks of one name that
// agree, and none for the built-in one. Here rustLoopWorded makes evaluate
// and evaluate-iterative differ on prices's looped variants. parse, a file
// morphism, agrees on every input a gap doesn't exempt, in every file, its
// inputs file among them, which names each file of its product without the
// language: its entries show once, with no sign. A gap marks negative's
// base under parse in each language, which exempts it from parse's
// built-in cross-check: its entry, and negative's over its variants, the
// base among them, show each language's line, with no sign, and the
// cross-check's popover lists it, with the tests whose gaps exempt it, as
// the hypercase's modal says. On negative's base, every evaluating test of both
// languages stopped at parse, so one entry stands for the two tests, with
// one sign for their cross-checks. The popover of a built-in cross-check
// says it is built in and what it compares, and lists the inputs that
// differ, with their files, the inputs of each language's variant both
// named. A hypercase's modal has a line for the built-in cross-check: the same
// files as the other language's test, or a file that differs from it,
// which opens its hypercase. The legend says what built in means.
func TestBuiltInCrossCheck(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rustLoopWorded(t, g)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	parseGo, evalGo, evalRust := goTest("parse"), goTest("evaluate"), rustTest("evaluate")

	if got, want := x.tests(), []string{"parse", "evaluate", "evaluate-iterative"}; !slices.Equal(got, want) {
		t.Fatalf("the matrix's tests are %q, want one of each name, %q", got, want)
	}
	// Each language registers evaluators-agree of its own tests, so each
	// has a line, which names its language.
	const agreesGo, agreesRust = "cross-check evaluators-agree go = 9", "cross-check evaluators-agree rust = 9"
	for test, want := range map[string][]string{
		"parse":              {"cross-check parse built in = 8"},
		"evaluate":           {agreesGo, agreesRust, "cross-check evaluate built in = 8 ≠ 1"},
		"evaluate-iterative": {agreesGo, agreesRust, "cross-check evaluate-iterative built in = 8 ≠ 1"},
	} {
		if got := x.lines()[test]; !slices.Equal(got, want) {
			t.Errorf("under %s's name, the cross-checks are %q, want %q", test, got, want)
		}
	}
	for _, tt := range []struct {
		what, archive string
		row           int
		want          string
	}{
		// Each language's line has the sign of the cross-check it
		// registers, and the entry the built-in one's, as it differs.
		// parse's entry, where the languages agree, shows once, with no
		// sign.
		{"prices's row, over its variants, which differ under the built-in cross-checks of evaluate and evaluate-iterative", langsPrices, 0,
			"parse: evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]≠"},
		// Where the languages agree, the entry shows once, with one sign
		// for the two cross-checks of one name that agree, and none for
		// the built-in one.
		{"negative's row, over its variants, of which a gap exempts the base under parse", langsNegative, 0,
			"parse:[go: rust:] evaluate:= evaluate-iterative:="},
		{"negative's base, exempt under parse, its evaluating tests stopped at parse in one entry", langsNegative, 1,
			"parse:[go: rust:] evaluate+evaluate-iterative:="},
	} {
		if got := x.signs(tt.archive, tt.row); got != tt.want {
			t.Errorf("%s: the signs are %q, want %q", tt.what, got, tt.want)
		}
	}

	// The built-in cross-check's popover, and a registered one's beside
	// it.
	const lead = "hypercase has it built in: a test of one name is one test, which each language runs, so on each variant it commits the same files in every language that runs it. A normal run fails where they differ, leaving out each hypercase a gap marks, or whose variant a gap marks."
	for _, tt := range []struct {
		test string
		n    int
		want []string
	}{
		{"evaluate", 0, []string{"evaluators-agree cross-check", "owner: " + langsAt, "patterns: *-iterative, *", "tests: evaluate-iterative/go, evaluate/go", "compares: every file", "inputs: = 9 agrees · ≠ 0 differs · ? 0 unpaired"}},
		{"evaluate", 2, []string{"evaluate cross-check built in", lead, "tests: evaluate/go, evaluate/rust", "compares: every file", "inputs: = 8 agrees · ≠ 1 differs · ? 0 unpaired · 0 exempt",
			"differs", "≠ sheet/prices/perturbation/looped/go and sheet/prices/perturbation/looped/rust in error.txtevaluate/go evaluate/rust"}},
		// Every input but negative's base agrees under parse.
		{"parse", 0, []string{"parse cross-check built in", lead, "tests: parse/go, parse/rust", "compares: every file", "inputs: = 8 agrees · ≠ 0 differs · ? 0 unpaired · 1 exempt",
			"exempt", "sheet/negative a gap marks the hypercase under parse/go, parse/rust"}},
	} {
		if got := x.pop(tt.test, tt.n); !slices.Equal(got, tt.want) {
			t.Errorf("the popover of the cross-check %d under %s's name says\n%q\nwant\n%q", tt.n, tt.test, got, tt.want)
		}
		eval[bool](t, ctx, `(document.getElementById('pop').hidePopover(), true)`)
	}

	// A hypercase's modal: prices's base, which agrees, and the other
	// language's test opens its hypercase; and negative's base under parse,
	// which a gap exempts in each language.
	x.load(link(page, "sheet/prices#"+evalGo, "", ""))
	if got, want := x.crossCheckLines(), []string{"section cross-checks", "= evaluators-agree the same files as evaluate-iterative/go", "= evaluate built in the same files as evaluate/rust"}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/go's hypercase of prices has the cross-check lines %q, want %q", got, want)
	}
	do(t, ctx, chromedp.Click(`#hypercase .chead .dim .val .cl:nth-child(2) button.link[data-open]`))
	if got, want := shown(t, ctx).Address, "sheet/prices#"+evalRust; got != want {
		t.Errorf("after a click on evaluate/rust in the built-in cross-check's line, the modal shows %s, want %s", got, want)
	}
	if got, want := x.crossCheckLines(), []string{"section cross-checks", "= evaluators-agree the same files as evaluate-iterative/rust", "= evaluate built in the same files as evaluate/go"}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/rust's hypercase of prices has the cross-check lines %q, want %q", got, want)
	}
	x.load(link(page, "sheet/negative#"+parseGo, "", ""))
	if got, want := x.crossCheckLines(), []string{"section cross-checks", "parse built in not compared a gap marks the hypercase under parse/go, parse/rust"}; !slices.Equal(got, want) {
		t.Errorf("the modal of parse/go's hypercase of negative has the cross-check lines %q, want %q", got, want)
	}
	if n := eval[int](t, ctx, `document.querySelectorAll('#hypercase .chead .dim .val .cl .lk').length`); n != 0 {
		t.Errorf("the line of a hypercase a gap exempts has %d signs, want none", n)
	}

	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#legend li')].map(x => x.textContent).filter(x => x.startsWith('built in'))`), []string{"built in hypercase’s own cross-check of a test’s languages: a test of one name is one test, which each language runs, so on each variant it commits the same files in every language that runs it"}; !slices.Equal(got, want) {
		t.Errorf("the legend says of built in %q, want %q", got, want)
	}
}

// TestBuiltInCrossCheckPerturbationRanges: over the toy's step 11 in both
// languages, as one corpus, whose tests past parse map ranges, the
// built-in cross-check of every test agrees on every input. A hypercase of a
// perturbation's variant runs on its own language's variant, and maps its
// ranges into the variant's own inputs, as
// perturbation/looped/go/in/sheet/A1 in Go's and
// perturbation/looped/rust/in/sheet/A1 in Rust's; each language's inputs
// file names the section without the variant's language,
// perturbation/looped/in/sheet/A1, so the two write the same file.
func TestBuiltInCrossCheckPerturbationRanges(t *testing.T) {
	t.Parallel()
	g := langsToyAt(t, "step11", "step11/rust")
	page, _ := serveAt(t, g, "step11", "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(page)
	want := map[string][]string{
		"import":   {"cross-check import built in = 6"},
		"parse":    {"cross-check parse built in = 30"},
		"calc":     {"cross-check calc built in = 30"},
		"resolve":  {"cross-check resolve built in = 34"},
		"format":   {"cross-check format built in = 34"},
		"evaluate": {"cross-check evaluate built in = 34"},
	}
	if got := x.lines(); !maps.EqualFunc(got, want, slices.Equal) {
		t.Errorf("the cross-checks under each test's name are\n%q\nwant\n%q", got, want)
	}
}

// TestBuiltInCrossCheckVariants: a built-in cross-check relates each
// language's test's hypercase of the variant its own language's perturbation of
// one name makes, which share a row: with prices's variants open, where
// rustLoopWorded words Rust's variant's error otherwise, evaluate's entry of
// looped's row shows each language's line, of its language's hypercase of its
// own variant, with the built-in cross-check's ≠, as the input's entry does,
// and each line opens its language's hypercase. The pointer on the entry outlines
// the entries evaluators-agree relates to it, in the row. The hypercase's modal
// names the other language's variant beside its test, which opens the hypercase
// of that variant. In align mode, which shows looped's rows alone, the sign
// stays, and its title names both variants, as the modal does.
func TestBuiltInCrossCheckVariants(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rustLoopWorded(t, g)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	evalGo, evalRust := goTest("evaluate"), rustTest("evaluate")
	const (
		loopedGo   = "sheet/prices/perturbation/looped/go"
		loopedRust = "sheet/prices/perturbation/looped/rust"
	)
	split := "parse: evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]≠"
	for n, want := range []string{split, "parse: evaluate:= evaluate-iterative:=", split} {
		if got := x.signs(langsPrices, n); got != want {
			t.Errorf("in prices's row %d, its input's then each row of its variants', the signs are %q, want %q", n, got, want)
		}
	}
	for i, want := range []string{loopedGo + "#" + evalGo, loopedRust + "#" + evalRust} {
		eval[bool](t, ctx, `((`+x.entryJS(langsPrices, 2, "evaluate")+`).querySelectorAll('.side')[`+strconv.Itoa(i)+`].querySelector('button.fwact').click(), true)`)
		if got := shown(t, ctx).Address; got != want {
			t.Errorf("after a click on line %d of evaluate's entry of looped's row, the modal shows %s, want %s", i, got, want)
		}
		x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	}
	const row = "perturbation looped go rust circular"
	th := func(test string) string { return "test " + test }
	const evaluate, iter = "evaluate", "evaluate-iterative"
	if got, want := x.point(x.entryJS(langsPrices, 2, evaluate)), []string{th(evaluate), th(iter), row + " × " + evaluate + " agrees", row + " × " + iter + " agrees"}; !slices.Equal(got, want) {
		t.Errorf("with the pointer over evaluate's entry of looped's row, the page outlines %q, want %q", got, want)
	}
	iterGo, iterRust := goTest("evaluate-iterative"), rustTest("evaluate-iterative")
	differs := func(other, of string) []string {
		return []string{"section cross-checks", "= evaluators-agree the same files as " + map[string]string{evalRust: iterGo, evalGo: iterRust}[other], "≠ evaluate built in error.txt differs from " + other + " of " + of}
	}
	x.load(link(page, loopedGo+"#"+evalGo, "", ""))
	if got, want := x.crossCheckLines(), differs(evalRust, loopedRust); !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/go's hypercase of looped/go's variant has the cross-check lines %q, want %q", got, want)
	}
	do(t, ctx, chromedp.Click(`#hypercase .chead .dim .val .cl:nth-child(2) button.link[data-open]`))
	if got, want := shown(t, ctx).Address, loopedRust+"#"+evalRust; got != want {
		t.Errorf("after a click on evaluate/rust in the built-in cross-check's line, the modal shows %s, want %s", got, want)
	}
	if got, want := x.crossCheckLines(), differs(evalGo, loopedGo); !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/rust's hypercase of looped/rust's variant has the cross-check lines %q, want %q", got, want)
	}

	// Align mode shows looped's row of each input.
	x.load(withMatrix(page, map[string]any{"mode": "align", "align": "perturbation/looped"}))
	if got := x.signs(langsPrices, 0); got != split {
		t.Errorf("in align mode, prices's row of looped has the signs %q, want %q", got, split)
	}
	if got, want := eval[[]string](t, ctx, `[...(`+x.entryJS(langsPrices, 0, "evaluate")+`).querySelectorAll(':scope > .lkw > .lks > .lk')].map(x => x.title)`), []string{
		"built-in cross-check evaluate: evaluate/go and evaluate/rust differ for " + loopedGo + " and " + loopedRust + ": error.txt",
	}; !slices.Equal(got, want) {
		t.Errorf("in align mode, the signs of evaluate's entry of looped's row say %q, want %q", got, want)
	}
	if got, want := x.point(x.entryJS(langsPrices, 0, evaluate)), []string{th(evaluate), th(iter), "prices × " + evaluate + " agrees", "prices × " + iter + " agrees"}; !slices.Equal(got, want) {
		t.Errorf("in align mode, with the pointer over evaluate's entry of looped's row, the page outlines %q, want %q", got, want)
	}
	eval[bool](t, ctx, `((`+x.entryJS(langsPrices, 0, "evaluate")+`).querySelector('.side button.fwact').click(), true)`)
	if got, want := shown(t, ctx).Address, loopedGo+"#"+evalGo; got != want {
		t.Errorf("in align mode, a click on go in evaluate's entry of looped's row shows %s, want %s", got, want)
	}
	if got, want := x.crossCheckLines(), differs(evalRust, loopedRust); !slices.Equal(got, want) {
		t.Errorf("in align mode, the modal of evaluate/go's hypercase of looped/go's variant has the cross-check lines %q, want %q", got, want)
	}
}

// TestBuiltInCrossCheckAgreesUnoutlined: where a built-in cross-check agrees,
// its entries have no sign of it, and the pointer outlines no entry for it.
// Here evaluate's languages agree on prices's looped variants, so with prices's
// variants open, evaluate's entry of looped's row is drawn once, and the
// pointer on it outlines the entries evaluators-agree relates to it in that
// row; and the pointer on the built-in cross-check's line under evaluate's
// name outlines no entry.
func TestBuiltInCrossCheckAgreesUnoutlined(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	const evaluate, iter = "evaluate", "evaluate-iterative"
	if got, want := x.lines()[evaluate], []string{"cross-check evaluators-agree go = 9", "cross-check evaluators-agree rust = 9", "cross-check evaluate built in = 9"}; !slices.Equal(got, want) {
		t.Fatalf("under evaluate's name, the cross-checks are %q, want %q", got, want)
	}
	if got, want := x.signs(langsPrices, 2), "parse: evaluate:= evaluate-iterative:="; got != want {
		t.Errorf("prices's row of looped has the signs %q, want %q", got, want)
	}
	const rowLooped = "perturbation looped go rust circular"
	th := func(test string) string { return "test " + test }
	for _, tt := range []struct {
		what, js string
		want     []string
	}{
		{"evaluate's entry of looped's row", x.entryJS(langsPrices, 2, evaluate),
			[]string{th(evaluate), th(iter), rowLooped + " × " + evaluate + " agrees", rowLooped + " × " + iter + " agrees"}},
		{"the built-in cross-check's line under evaluate's name", headerJS(evaluate) + `.querySelectorAll('.crosscheck')[2]`,
			[]string{th(evaluate) + " dotted"}},
	} {
		if got := x.point(tt.js); !slices.Equal(got, tt.want) {
			t.Errorf("with the pointer over %s, the page outlines %q, want %q", tt.what, got, tt.want)
		}
	}
}

// TestBuiltInCrossCheckSince: given a base, a test changed in one language
// alone shows each language's line, and the built-in cross-check's sign.
// Here Go's evaluating tests total prices otherwise, so they changed, and
// Rust's didn't: evaluate and evaluate-iterative differ on prices's base,
// and evaluators-agree, of each language's own tests, agrees in each. With
// the tests with no change folded away, evaluate and evaluate-iterative
// show, as each changed in Go, each with every language's cross-checks and
// a line of each language in prices's entry, and the pointer on evaluate's
// entry outlines evaluate-iterative's; the cross-check's popover names
// evaluate/rust, and opens its hypercase. With them shown, parse, which didn't
// change, shows after them, once, as its languages agree. The hypercase's modal says which file differs from
// evaluate/rust's.
func TestBuiltInCrossCheckSince(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("both languages")
	const total = "  |    A    |    B    |\n--+---------+---------+\n1 | 4       | 6       |\n2 | 11      |         |\n"
	rewrite(t, g, langsPrices, map[string]string{
		archive.InputID{}.Out(archive.NewTestID("evaluate", lang.Go), "table.txt").String():           total,
		archive.InputID{}.Out(archive.NewTestID("evaluate-iterative", lang.Go), "table.txt").String(): total,
	})
	page, _ := serveAt(t, g, langsAt, "HEAD")
	ctx := tab(t)
	x := grid{t, ctx}
	evalGo, evalRust := goTest("evaluate"), rustTest("evaluate")
	const evaluate, iter = "evaluate", "evaluate-iterative"
	at := func(test, how string) string { return fmt.Sprintf("prices × %s %s", test, how) }
	th := func(test string) string { return "test " + test }

	x.load(page)
	if got, want := x.tests(), []string{evaluate, iter}; !slices.Equal(got, want) {
		t.Fatalf("with the tests with no change folded away, the matrix's tests are %q, want %q", got, want)
	}
	const agreesGo, agreesRust = "cross-check evaluators-agree go = 9", "cross-check evaluators-agree rust = 9"
	for test, want := range map[string][]string{
		evaluate: {agreesGo, agreesRust, "cross-check evaluate built in = 8 ≠ 1"},
		iter:     {agreesGo, agreesRust, "cross-check evaluate-iterative built in = 8 ≠ 1"},
	} {
		if got := x.lines()[test]; !slices.Equal(got, want) {
			t.Errorf("with the tests with no change folded away, under %s's name, the cross-checks are %q, want %q", test, got, want)
		}
	}
	if got, want := x.signs(langsPrices, 0), "evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]≠ fold:"; got != want {
		t.Errorf("with the tests with no change folded away, prices's signs are %q, want %q", got, want)
	}
	if got, want := x.sides(langsPrices, 0, evaluate), []string{"go Δ=", "rust 2="}; !slices.Equal(got, want) {
		t.Errorf("with the tests with no change folded away, evaluate's entry of prices has the lines %q, want Go's changed and Rust's not, %q", got, want)
	}
	if got, want := x.point(x.entryJS(langsPrices, 0, evaluate)), []string{th(evaluate), th(iter), at(evaluate, "agrees"), at(iter, "agrees")}; !slices.Equal(got, want) {
		t.Errorf("with the tests with no change folded away, and the pointer over evaluate/go's entry of prices, the page outlines %q, want %q", got, want)
	}
	if got, want := x.pop(evaluate, 2), []string{"evaluate cross-check built in",
		"hypercase has it built in: a test of one name is one test, which each language runs, so on each variant it commits the same files in every language that runs it. A normal run fails where they differ, leaving out each hypercase a gap marks, or whose variant a gap marks.",
		"tests: evaluate/go, evaluate/rust", "compares: every file", "inputs: = 8 agrees · ≠ 1 differs · ? 0 unpaired · 0 exempt",
		"differs", "≠ sheet/prices in table.txtevaluate/go evaluate/rust"}; !slices.Equal(got, want) {
		t.Errorf("with the tests with no change folded away, evaluate's built-in cross-check's popover says\n%q\nwant\n%q", got, want)
	}
	do(t, ctx, chromedp.Click(`#pop ul.drill li button.link[data-open]:nth-of-type(2)`))
	if got, want := shown(t, ctx).Address, "sheet/prices#"+evalRust; got != want {
		t.Errorf("after a click on evaluate/rust in the popover, the modal shows %s, want %s", got, want)
	}

	x.load(withMatrix(page, map[string]any{"ut": true}))
	if got, want := x.tests(), []string{evaluate, iter, "parse"}; !slices.Equal(got, want) {
		t.Fatalf("with the tests with no change shown, the matrix's tests are %q, want %q", got, want)
	}
	if got, want := x.signs(langsPrices, 0), "evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]≠ parse: fold:"; got != want {
		t.Errorf("with the tests with no change shown, prices's signs are %q, want %q", got, want)
	}
	if got, want := x.point(x.entryJS(langsPrices, 0, evaluate)), []string{th(evaluate), th(iter), at(evaluate, "agrees"), at(iter, "agrees")}; !slices.Equal(got, want) {
		t.Errorf("with the tests with no change shown, and the pointer over evaluate/go's entry of prices, the page outlines %q, want %q", got, want)
	}
	x.load(link(page, "sheet/prices#"+evalGo, "", ""))
	if got, want := x.crossCheckLines(), []string{"section cross-checks", "= evaluators-agree the same files as evaluate-iterative/go", "≠ evaluate built in table.txt differs from evaluate/rust"}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/go's hypercase of prices has the cross-check lines %q, want %q", got, want)
	}
}

// TestStoppedFlash: a stopped entry's "stopped at" names the morphism its
// hypercases stopped at, and a click on it marks the morphism's entries in the
// entry's rows: those of the test of that name that has a language of the
// entry's. In the Go toy, csv/wrapped's evaluate stopped at parse, so its
// click marks parse's entry; in both languages, negative's base stopped at
// parse under both evaluating tests in both languages, in one entry, whose
// click marks parse's, which shows both languages' hypercases.
func TestStoppedFlash(t *testing.T) {
	t.Parallel()
	ctx := tab(t)
	x := grid{t, ctx}
	flashed := func(archive string, n int, test string) []string {
		eval[bool](t, ctx, `((`+x.entryJS(archive, n, test)+`).querySelector('[data-stopped]').click(), true)`)
		return eval[[]string](t, ctx, `(() => {
			const names = `+namesJS+`;
			return [...document.querySelectorAll('#matrix td.flash')].map(td => (td.parentElement.querySelector('th.rh button.name') || td.parentElement.querySelector('th.rh')).textContent.trim().replace(/\s+/g, ' ') + ' × ' + names[Number(td.dataset.rc.split(',')[1])]);
		})()`)
	}
	page, _ := serve(t, toy(t), "")
	const wrapped = "step11/testdata/csv/wrapped.txtar"
	x.load(page)
	if got, want := flashed(wrapped, 0, "evaluate"), []string{"wrapped × parse"}; !slices.Equal(got, want) {
		t.Errorf("in the Go toy, a click on stopped at parse in wrapped's entry under evaluate marks %q, want %q", got, want)
	}
	page, _ = serveAt(t, langsToy(t), langsAt, "")
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	if got, want := flashed(langsNegative, 1, "evaluate"), []string{"base × parse"}; !slices.Equal(got, want) {
		t.Errorf("in both languages, a click on stopped at parse in negative's base's entry under the evaluating tests marks %q, want %q", got, want)
	}
}

// pairs are the signs after the names of the perturbations' variants in the
// matrix's row headers, each after its row's variant and before its title.
func (x grid) pairs() []string {
	return eval[[]string](x.t, x.ctx, `[...document.querySelectorAll('#matrix th.rh')].filter(th => th.querySelector('.vp')).map(th => {
		const vp = th.querySelector('.vp');
		return th.querySelector('.vname').textContent.trim().replace(/\s+/g, ' ') + ' ' + vp.textContent + ' ' + vp.title;
	})`)
}

// TestVariantPairs: where two languages list a perturbation of one name for a
// corpus's type, as looped in the sheets toy's step 11 in Go and in Rust, the
// variants it makes share a row, whose header carries, once, the sign of the
// variants' pair, which compares the variants themselves: their in/ trees, and
// their delete and declined sections, as a normal run's root-package check
// does. The two languages' looped make the same variant of prices, so the
// header has =, titled with both variants. Where Rust's looped makes prices's
// sheet/table.txt otherwise, a variant a normal run fails on, the header has
// ≠, titled with the section that differs, though each test's hypercases on the
// two variants, whose files are as they were, still agree, so their entries
// are drawn once, with no sign of their built-in cross-checks. The legend
// says what the signs mean. In align mode, the aligned row's header in each
// input has its sign.
func TestVariantPairs(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	ctx := tab(t)
	x := grid{t, ctx}
	const lead = "a perturbation of one name makes the same variant in every language: "
	same := "perturbation looped = " + lead + "looped/go and looped/rust are the same"
	agree, _ := serveAt(t, g, langsAt, "")
	x.load(withMatrix(agree, map[string]any{"vo": []string{langsPrices}}))
	if got, want := x.pairs(), []string{same}; !slices.Equal(got, want) {
		t.Errorf("where the variants agree, the signs of prices's variants are\n%q\nwant\n%q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#legend .lg')].filter(g => g.querySelector('h4').textContent === 'after a perturbation’s name, in its row of each language’s variant').flatMap(g => [...g.querySelectorAll('li')].map(li => li.textContent))`),
		[]string{"=agrees its languages’ variants are the same", "≠differs some section differs between its languages’ variants", "?unpaired some language’s variant isn’t written"}; !slices.Equal(got, want) {
		t.Errorf("the legend says of the variants' signs %q, want %q", got, want)
	}

	rewrite(t, g, langsPrices, map[string]string{archive.PerturbationID("looped", rust).In("sheet/table.txt").String(): "A1 =A1+1\n"})
	differ, _ := serveAt(t, g, langsAt, "")
	x.load(withMatrix(differ, map[string]any{"vo": []string{langsPrices}}))
	differs := "perturbation looped ≠ " + lead + "looped/go and looped/rust differ in in/sheet/table.txt"
	if got, want := x.pairs(), []string{differs}; !slices.Equal(got, want) {
		t.Errorf("where the variants differ, the signs of prices's variants are\n%q\nwant\n%q", got, want)
	}
	// The entries are drawn once, the evaluating tests' with the signs of
	// evaluators-agree, and none with the sign of its built-in cross-check,
	// which agrees.
	if got, want := x.signs(langsPrices, 2), "parse: evaluate:= evaluate-iterative:="; got != want {
		t.Errorf("prices's row of looped: the entries' signs are %q, want %q", got, want)
	}

	x.load(withMatrix(differ, map[string]any{"mode": "align", "align": "perturbation/looped"}))
	if got, want := x.pairs(), []string{same, same, differs, same}; !slices.Equal(got, want) {
		t.Errorf("in align mode, the signs of the rows of looped of loop, negative, prices and twice are\n%q\nwant\n%q", got, want)
	}
}

// TestVariantPairExempt: where Go's looped makes negative's
// sheet/table.txt otherwise than Rust's, and a gap marks Go's variant, as
// a line perturbation/looped/go * added to negative's gaps does, the gap
// exempts the variants' pair, which the root-package check then doesn't
// compare. The header of the variants' row has no sign, though the
// variants differ, but the words not compared, titled with the variant the
// gap marks, and says known gap after the marked one's language. Prices's
// variants, which no gap marks, keep their =, and the legend says what not
// compared means. The gap exempts the hypercases on the two variants from
// evaluate's built-in cross-check too: the line of each hypercase's modal, and
// the cross-check's popover, say the gap marks the variant of Go's hypercase,
// which has no gap of its own, and negative's entry under evaluate shows
// each language's line apart, though the lines draw alike, its title
// saying the cross-check leaves Go's hypercase out.
func TestVariantPairExempt(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	ctx := tab(t)
	x := grid{t, ctx}
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(langsNegative)))
	if err != nil {
		t.Fatal(err)
	}
	gaps, _ := archive.Parse(data).Section(archive.Gaps)
	rewrite(t, g, langsNegative, map[string]string{
		archive.Gaps: string(gaps) + "perturbation/looped/go * looped's variant of negative is wrong. Waits on sheets#3.\n",
		archive.PerturbationID("looped", lang.Go).In("sheet/table.txt").String(): "A1 =A1+1\n",
	})
	page, _ := serveAt(t, g, langsAt, "")
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative, langsPrices}}))
	const lead = "a perturbation of one name makes the same variant in every language"
	if got, want := x.pairs(), []string{
		"perturbation looped not compared " + lead + ", but a gap marks looped/go, which says that variant is wrong, so the variants aren’t compared",
		"perturbation looped = " + lead + ": looped/go and looped/rust are the same",
	}; !slices.Equal(got, want) {
		t.Errorf("where a gap marks negative's looped/go, the signs of negative's and prices's variants are\n%q\nwant\n%q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#matrix th.rh')].filter(th => th.querySelector('.vp') && th.querySelector('.vp').textContent === 'not compared').map(th => th.textContent.trim().replace(/\s+/g, ' '))`),
		[]string{"perturbation looped not compared go known gap rust circular"}; !slices.Equal(got, want) {
		t.Errorf("the header of negative's variants reads %q, want %q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#legend .lg')].filter(g => g.querySelector('h4').textContent === 'after a perturbation’s name, in its row of each language’s variant').flatMap(g => [...g.querySelectorAll('li')].map(li => li.textContent))`),
		[]string{"=agrees its languages’ variants are the same", "≠differs some section differs between its languages’ variants", "?unpaired some language’s variant isn’t written", "not comparedexempt a gap marks some of its languages’ variants, which says they are wrong, and leaves fewer than two to compare"}; !slices.Equal(got, want) {
		t.Errorf("the legend says of the variants' signs %q, want %q", got, want)
	}
	if got, want := x.sides(langsNegative, 0, "evaluate"), []string{"go 1=", "rust 1="}; !slices.Equal(got, want) {
		t.Errorf("evaluate's entry of negative has the lines %q, want %q", got, want)
	}
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsNegative, 0, "evaluate")+`).title`),
		"negative × evaluate in go and rust (via parse) · the built-in cross-check leaves out go, as a gap marks its hypercase, or its variant\ngo: 1 hypercase\nrust: 1 hypercase"; got != want {
		t.Errorf("evaluate's entry of negative is titled\n%q\nwant\n%q", got, want)
	}
	evalGo, evalRust := goTest("evaluate"), rustTest("evaluate")
	looped := func(l string) string { return "sheet/negative/" + archive.PerturbationID("looped", l).String() }
	if got, want := x.pop("evaluate", 2), "sheet/negative/perturbation/looped/go and sheet/negative/perturbation/looped/rust a gap marks the variant of the hypercase under "+evalGo; !slices.Contains(got, want) {
		t.Errorf("the built-in cross-check's popover says %q, want the item %q", got, want)
	}
	eval[bool](t, ctx, `(document.getElementById('pop').hidePopover(), true)`)
	builtIn := func() []string {
		return slices.DeleteFunc(x.crossCheckLines(), func(l string) bool { return !strings.HasPrefix(l, "evaluate built in") })
	}
	x.load(link(page, looped(lang.Go)+"#"+evalGo, "", ""))
	if got, want := builtIn(), []string{"evaluate built in not compared a gap marks the variant of the hypercase under " + evalGo}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/go's hypercase of negative's looped/go has the built-in cross-check's lines %q, want %q", got, want)
	}
	x.load(link(page, looped(rust)+"#"+evalRust, "", ""))
	if got, want := builtIn(), []string{"evaluate built in not compared a gap marks the variant of the hypercase under " + evalGo + " of " + looped(lang.Go)}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/rust's hypercase of negative's looped/rust has the built-in cross-check's lines %q, want %q", got, want)
	}
}

// withZigSections gives the archive p of langsToy's repository g, which
// withUnwritten gives zig, zig's sections: a copy of each of Rust's, of its
// hypercases and of the variants its perturbations make, as zig's update would
// write them.
func withZigSections(t *testing.T, g *gittest.Repo, p string) {
	t.Helper()
	withSectionsAs(t, g, p, zig)
}

// withSectionsAs is withZigSections for the language l, which
// withUnwrittenAs gives g.
func withSectionsAs(t *testing.T, g *gittest.Repo, p, l string) {
	t.Helper()
	a := archive.Parse(merged(t, g, p))
	for _, sec := range slices.Clone(a.Sections) {
		m, err := archive.ParseMember(sec.Name)
		if err != nil {
			t.Fatal(err)
		}
		in, made := m.Input(), m.Input().Kind() == archive.Perturbation && m.Input().Lang() == rust
		if made {
			in = archive.PerturbationID(in.Name(), l)
		}
		test := archive.NewTestID(m.Test().Name(), l)
		switch {
		case m.Top() == archive.Out && m.Test().Lang() == rust:
			a.Sections = append(a.Sections, archive.Section{Name: in.Out(test, m.Path()).String(), Data: sec.Data})
		case m.Top() == archive.Via && m.Test().Lang() == rust:
			a.Sections = append(a.Sections, archive.Section{Name: in.Via(test, m.Path()).String(), Data: sec.Data})
		case made && m.Top() == archive.In:
			a.Sections = append(a.Sections, archive.Section{Name: in.In(m.Path()).String(), Data: sec.Data})
		case made:
			a.Sections = append(a.Sections, archive.Section{Name: in.Section(m.Top()).String(), Data: sec.Data})
		}
	}
	write(t, g, map[string]string{p: string(a.Place().Format())})
}

// TestBuiltInCrossCheckMarked: where three languages, Go, Rust and zig,
// whose sections of prices are Rust's, run a test of one name, a gap that
// marks Go's hypercase of prices leaves it out, and the built-in cross-check
// compares Rust's and zig's, which differ where zig's evaluate prints
// another table. The entry shows each language's line: Go's says not
// compared, and the entry has the built-in cross-check's ≠; the line of
// Go's hypercase's modal says not compared, and the gap that marks it, and
// Rust's says the file differs from zig's, and names the gap that leaves
// Go's out; the cross-check's popover lists the input as differing, with
// the gap. Where a gap marks Go's variant of looped, and zig's looped makes
// another table, the pair compares Rust's and zig's variants: their row's
// header has ≠, titled with the section that differs and the variant the
// gap marks.
func TestBuiltInCrossCheckMarked(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withUnwritten(t, g)
	withZigSections(t, g, langsPrices)
	evalGo, evalRust, evalZig := goTest("evaluate"), rustTest("evaluate"), archive.NewTestID("evaluate", zig).String()
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(langsPrices)))
	if err != nil {
		t.Fatal(err)
	}
	a := archive.Parse(data)
	a.Sections = append(a.Sections, archive.Section{Name: archive.Gaps, Data: []byte(evalGo + " Go's evaluate is wrong on prices. Waits on sheets#3.\nperturbation/looped/go * Go's looped is wrong on prices. Waits on sheets#3.\n")})
	g.Write(map[string]string{langsPrices: string(a.Place().Format())})
	rewrite(t, g, langsPrices, map[string]string{
		archive.InputID{}.Out(archive.NewTestID("evaluate", zig), "table.txt").String(): "A1 0\n",
		archive.PerturbationID("looped", zig).In("sheet/table.txt").String():            "A1 =A1+2\n",
	})
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	// parse's entry, whose languages agree, shows once. zig's
	// evaluators-agree, of its evaluate and its evaluate-iterative,
	// differs, so evaluate-iterative's entry, whose languages the built-in
	// cross-check finds alike, shows each language's line.
	if got, want := x.signs(langsPrices, 1), "parse: evaluate:[go:= rust:= zig:≠]≠ evaluate-iterative:[go:= rust:= zig:≠]"; got != want {
		t.Errorf("prices's base: the signs are %q, want %q", got, want)
	}
	if got, want := x.sides(langsPrices, 1, "evaluate"), []string{"go passed not compared=", "rust passed=", "zig passed≠"}; !slices.Equal(got, want) {
		t.Errorf("evaluate's entry of prices's base has the lines %q, want %q", got, want)
	}
	if got, want := x.pop("evaluate", 3), "≠ sheet/prices in table.txt a gap marks the hypercase under "+evalGo+evalGo+" "+evalRust+" "+evalZig; !slices.Contains(got, want) {
		t.Errorf("the built-in cross-check's popover says %q, want the item %q", got, want)
	}
	eval[bool](t, ctx, `(document.getElementById('pop').hidePopover(), true)`)
	const (
		lead = "a perturbation of one name makes the same variant in every language"
		gap  = "; looped/go isn’t compared: a gap marks it, which says it is wrong"
	)
	if got, want := x.pairs(), []string{
		"perturbation looped ≠ " + lead + ": looped/rust and looped/zig differ in in/sheet/table.txt" + gap,
	}; !slices.Equal(got, want) {
		t.Errorf("the signs of prices's variants are\n%q\nwant\n%q", got, want)
	}
	builtIn := func() []string {
		return slices.DeleteFunc(x.crossCheckLines(), func(l string) bool { return !strings.Contains(l, "evaluate built in") })
	}
	x.load(link(page, "sheet/prices#"+evalGo, "", ""))
	if got, want := builtIn(), []string{"evaluate built in not compared a gap marks the hypercase under " + evalGo}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/go's hypercase of prices has the built-in cross-check's lines %q, want %q", got, want)
	}
	x.load(link(page, "sheet/prices#"+evalRust, "", ""))
	if got, want := builtIn(), []string{"≠ evaluate built in table.txt differs from " + evalZig + " a gap marks the hypercase under " + evalGo}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/rust's hypercase of prices has the built-in cross-check's lines %q, want %q", got, want)
	}
}

// TestVariantPairMarkedMany: the title of the sign of a pair of a
// perturbation's variants names the variants a gap marks, which the pair
// doesn't compare, in the number it marks. Here zig and a fourth language,
// typescript, make looped's variant of prices as Rust does, and a gap marks
// Go's and Rust's, each made otherwise, which leaves zig's and typescript's
// to compare.
func TestVariantPairMarkedMany(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	const ts = "typescript"
	for _, l := range []string{zig, ts} {
		withUnwrittenAs(t, g, l)
		withSectionsAs(t, g, langsPrices, l)
	}
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(langsPrices)))
	if err != nil {
		t.Fatal(err)
	}
	a := archive.Parse(data)
	a.Sections = append(a.Sections, archive.Section{Name: archive.Gaps, Data: []byte("perturbation/looped/go * Go's looped is wrong on prices. Waits on sheets#3.\nperturbation/looped/rust * Rust's looped is wrong on prices. Waits on sheets#3.\n")})
	g.Write(map[string]string{langsPrices: string(a.Place().Format())})
	rewrite(t, g, langsPrices, map[string]string{
		archive.PerturbationID("looped", lang.Go).In("sheet/table.txt").String(): "A1 =A1+1\n",
		archive.PerturbationID("looped", rust).In("sheet/table.txt").String():    "A1 =A1+3\n",
	})
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	if got, want := x.pairs(), []string{
		"perturbation looped = a perturbation of one name makes the same variant in every language: looped/typescript and looped/zig are the same; looped/go and looped/rust aren’t compared: a gap marks them, which says they are wrong",
	}; !slices.Equal(got, want) {
		t.Errorf("the signs of prices's variants are\n%q\nwant\n%q", got, want)
	}
}

// TestBuiltInCrossCheckUnwritten: where a third language, zig, registers
// the tests and the perturbation the other two do, and its update hasn't
// written its hypercases or its variants, the built-in cross-check still
// compares the hypercases the other two wrote, as the root-package check does.
// Where rustLoopWorded makes evaluate's hypercases differ on prices's looped
// variants, the input differs, and its sign, the popover's item and the
// hypercase modal's line name zig's test too, which has no hypercase. Where Go's and
// Rust's hypercases agree, the input is unpaired, and the entry shows each
// language's line, zig's with no outcome. So is the pair of looped's
// variants, which Go's and Rust's looped made alike, and whose zig variant
// isn't written: the header of their row has ?, titled with the variants
// that are the same and the one that isn't written.
func TestBuiltInCrossCheckUnwritten(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rustLoopWorded(t, g)
	withUnwritten(t, g)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	evalGo, evalRust, evalZig := goTest("evaluate"), rustTest("evaluate"), archive.NewTestID("evaluate", zig).String()
	if got, want := x.lines()["evaluate"], []string{"cross-check evaluators-agree go = 9", "cross-check evaluators-agree rust = 9", "cross-check evaluate built in ≠ 1 ? 8"}; !slices.Equal(got, want) {
		t.Errorf("under evaluate's name, the cross-checks are %q, want %q", got, want)
	}
	// On prices's base, each entry shows each language's line, zig's with
	// no outcome, and the built-in cross-check's ?.
	if got, want := x.signs(langsPrices, 1), "parse:[go: rust: zig:]? evaluate:[go:= rust:= zig:]? evaluate-iterative:[go:= rust:= zig:]?"; got != want {
		t.Errorf("prices's base: the signs are %q, want %q", got, want)
	}
	if got, want := x.sides(langsPrices, 1, "evaluate"), []string{"go passed=", "rust passed=", "zig no outcome"}; !slices.Equal(got, want) {
		t.Errorf("evaluate's entry of prices's base has the lines %q, want %q", got, want)
	}
	looped := func(l string) string { return "sheet/prices/" + archive.PerturbationID("looped", l).String() }
	loopedGo, loopedRust, loopedZig := looped(lang.Go), looped(rust), looped(zig)
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 2, "evaluate")+`).querySelector(':scope > .lkw > .lks > .lk').title`),
		"built-in cross-check evaluate: "+evalGo+" and "+evalRust+" differ for "+loopedGo+", "+loopedRust+" and "+loopedZig+": error.txt; "+evalZig+" has no hypercase"; got != want {
		t.Errorf("the title of the built-in cross-check's sign in evaluate's entry of looped's row is %q, want %q", got, want)
	}
	if got := x.pop("evaluate", 2); !slices.Contains(got, "≠ "+loopedGo+", "+loopedRust+" and "+loopedZig+" in error.txt no hypercase under "+evalZig+evalGo+" "+evalRust+" "+evalZig) ||
		!slices.Contains(got, "? sheet/prices no hypercase under "+evalZig) {
		t.Errorf("the built-in cross-check's popover says %q, want looped's variants differing in error.txt with no hypercase under %s, and prices unpaired", got, evalZig)
	}
	eval[bool](t, ctx, `(document.getElementById('pop').hidePopover(), true)`)
	const same = "a perturbation of one name makes the same variant in every language: "
	if got, want := x.pairs(), []string{
		"perturbation looped ? " + same + "looped/go and looped/rust are the same; looped/zig has no variant written",
	}; !slices.Equal(got, want) {
		t.Errorf("the signs of prices's variants are\n%q\nwant\n%q", got, want)
	}
	x.load(link(page, loopedGo+"#"+evalGo, "", ""))
	if got, want := x.crossCheckLines(), []string{"section cross-checks", "= evaluators-agree the same files as evaluate-iterative/go", "≠ evaluate built in error.txt differs from " + evalRust + " of " + loopedRust + " no hypercase under " + evalZig}; !slices.Equal(got, want) {
		t.Errorf("the modal of evaluate/go's hypercase of looped/go's variant has the cross-check lines %q, want %q", got, want)
	}
}

// TestTestLanguages: a test of one name is one test of the matrix, which
// names the languages that run it under its name, and an entry shows once
// where its languages' hypercases agree, and each language's line where they
// don't. Here withAudit gives langsToy audit, a test only Go runs, beside
// parse, evaluate and evaluate-iterative, which Go and Rust both run, and
// Rust's parse makes prices's cells/A1 otherwise: audit's header names go
// alone, and its entry of looped's row, of the variant each language's
// looped makes, shows Go's hypercase alone.
// On negative's base, every evaluating test stopped at parse in every
// language it runs in, so one entry stands for audit, evaluate and
// evaluate-iterative, titled with each test's languages. An entry shown
// once says in its title that each language's hypercase is the same; one that
// shows each language's line says why: what the built-in cross-check
// found, or that a gap leaves the languages out of it. A line's language
// opens that language's hypercase, whose modal names the test with its
// language; a click on an entry shown once opens its first language's.
// The test's name opens a popover with a section for each language.
func TestTestLanguages(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withAudit(t, g, lang.Go)
	rewrite(t, g, langsPrices, map[string]string{archive.InputID{}.Via(archive.NewTestID("parse", rust), "cells/A1").String(): "5\n"})
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative, langsPrices}}))
	if got, want := x.tests(), []string{"parse", "audit", "evaluate", "evaluate-iterative"}; !slices.Equal(got, want) {
		t.Fatalf("the matrix's tests are %q, want %q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#matrix th.test')].map(th => th.querySelector('button.name').textContent + ':' + [...th.querySelectorAll(':scope > .fw.lang')].map(x => ' ' + x.textContent).join(''))`),
		[]string{"parse: go rust", "audit: go", "evaluate: go rust", "evaluate-iterative: go rust"}; !slices.Equal(got, want) {
		t.Errorf("the tests' headers name the languages %q, want %q", got, want)
	}
	for _, tt := range []struct {
		what, archive string
		row           int
		want          string
	}{
		{"negative's row", langsNegative, 0, "parse:[go: rust:] audit: evaluate:= evaluate-iterative:="},
		{"negative's base", langsNegative, 1, "parse:[go: rust:] audit+evaluate+evaluate-iterative:="},
		{"negative's row of looped", langsNegative, 2, "parse: audit: evaluate:= evaluate-iterative:="},
	} {
		if got := x.signs(tt.archive, tt.row); got != tt.want {
			t.Errorf("%s: the signs are %q, want %q", tt.what, got, tt.want)
		}
	}
	title := func(js string) string { return eval[string](t, ctx, `(`+js+`).title`) }
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsNegative, 2, "audit")+`).textContent.trim().replace(/\s+/g, ' ')`), "passed"; got != want {
		t.Errorf("audit's entry of negative's row of looped says %q, want %q", got, want)
	}
	if got, want := title(x.entryJS(langsNegative, 2, "audit")), "negative · perturbation looped × audit in go (via parse)"; got != want {
		t.Errorf("audit's entry of negative's row of looped is titled %q, want %q", got, want)
	}
	for _, tt := range []struct {
		what, js, want string
	}{
		{"the entry of negative's base under the evaluating tests", x.entryJS(langsNegative, 1, "audit"),
			"negative · base × 3 tests (audit in go, evaluate in go and rust, evaluate-iterative in go and rust) · the same in each"},
		{"evaluate's entry of prices", x.entryJS(langsPrices, 0, "evaluate"),
			"prices × evaluate in go and rust (via parse): 2 hypercases · the same in each"},
		{"parse's entry of prices", x.entryJS(langsPrices, 0, "parse"),
			"prices × parse in go and rust (direct) · built-in cross-check parse: of 2 variants: 1 agree, 1 differ\ngo: 2 hypercases\nrust: 2 hypercases"},
		{"parse's entry of negative's base", x.entryJS(langsNegative, 1, "parse"),
			"negative · base × parse in go and rust (direct) · the built-in cross-check leaves out go and rust, as a gap marks each one’s hypercase, or its variant\ngo\nrust"},
	} {
		if got := title(tt.js); got != tt.want {
			t.Errorf("the title of %s is\n%q\nwant\n%q", tt.what, got, tt.want)
		}
	}
	if got, want := x.sides(langsNegative, 1, "parse"), []string{"go failed not compared", "rust failed not compared"}; !slices.Equal(got, want) {
		t.Errorf("parse's entry of negative's base has the lines %q, want %q", got, want)
	}

	testLine := func() string {
		return eval[string](t, ctx, `[...document.querySelectorAll('#hypercase .chead .dim')].find(x => x.querySelector('.lab').textContent === 'test').querySelector('.val').textContent`)
	}
	eval[bool](t, ctx, `((`+x.entryJS(langsPrices, 1, "parse")+`).querySelectorAll('.side')[1].querySelector('button.fwact').click(), true)`)
	if got, want := shown(t, ctx).Address, "sheet/prices#"+rustTest("parse"); got != want {
		t.Errorf("after a click on rust in parse's entry of prices's base, the modal shows %s, want %s", got, want)
	}
	if got, want := testLine(), "parse rust"; got != want {
		t.Errorf("the modal of parse/rust's hypercase of prices names the test %q, want %q", got, want)
	}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	eval[bool](t, ctx, `((`+x.entryJS(langsPrices, 1, "evaluate")+`).click(), true)`)
	if got, want := shown(t, ctx).Address, "sheet/prices#"+goTest("evaluate"); got != want {
		t.Errorf("after a click on evaluate's entry of prices's base, the modal shows %s, want %s", got, want)
	}
	x.load(page)
	eval[bool](t, ctx, `(`+headerJS("evaluate")+`.querySelector('button.name').click(), true)`)
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#pop h3, #pop h4, #pop dt')].map(x => x.tagName === 'DT' ? x.textContent + ': ' + x.nextElementSibling.textContent : x.textContent)`)[:4],
		[]string{"evaluate test", "languages: go rust", "go", "owner: " + langsAt}; !slices.Equal(got, want) {
		t.Errorf("evaluate's popover begins %q, want %q", got, want)
	}
}

// TestTestLanguagesOneHypercase: an entry drawn once acts as its first language's
// does, so where each language's hypercase of an input is its one hypercase, a click
// on the entry opens that language's hypercase, as a click on a hypercase of one
// language's one hypercase does. In a split entry, each line's language opens that
// language's one hypercase. Here langsToy has no perturbation, so each hypercase is
// the input's one hypercase. In a second repository only Go's perturbation is taken
// out, so Go's hypercase of prices under parse has one member, its hypercase, as
// Go's parse runs on none of Rust's variants, and Go's line opens it, while
// Rust's, of two hypercases, opens none.
func TestTestLanguagesOneHypercase(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withoutPerturbations(t, g, lang.Go, rust)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(page)
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 0, "evaluate")+`).title`), "prices × evaluate in go and rust (via parse): 1 hypercase · the same in each"; got != want {
		t.Fatalf("evaluate's entry of prices is titled %q, want %q", got, want)
	}
	eval[bool](t, ctx, `((`+x.entryJS(langsPrices, 0, "evaluate")+`).click(), true)`)
	if got, want := shown(t, ctx).Address, "sheet/prices#"+goTest("evaluate"); got != want {
		t.Errorf("after a click on evaluate's entry of prices, the modal shows %s, want %s", got, want)
	}
	x.load(page)
	if got, want := x.sides(langsNegative, 0, "parse"), []string{"go 1 not compared", "rust 1 not compared"}; !slices.Equal(got, want) {
		t.Fatalf("parse's entry of negative has the lines %q, want %q", got, want)
	}
	eval[bool](t, ctx, `((`+x.entryJS(langsNegative, 0, "parse")+`).querySelectorAll('.side')[1].querySelector('button.fwact').click(), true)`)
	if got, want := shown(t, ctx).Address, "sheet/negative#"+rustTest("parse"); got != want {
		t.Errorf("after a click on rust in parse's entry of negative, the modal shows %s, want %s", got, want)
	}

	g = langsToy(t)
	withoutPerturbations(t, g, lang.Go)
	page, _ = serveAt(t, g, langsAt, "")
	x.load(page)
	if got, want := x.sides(langsPrices, 0, "parse"), []string{"go 1", "rust 2"}; !slices.Equal(got, want) {
		t.Fatalf("with Rust's perturbation alone, parse's entry of prices has the lines %q, want %q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `[...(`+x.entryJS(langsPrices, 0, "parse")+`).querySelectorAll('.side')].map(s => s.firstElementChild.tagName)`), []string{"BUTTON", "SPAN"}; !slices.Equal(got, want) {
		t.Errorf("with Rust's perturbation alone, the languages of parse's entry of prices are %q, want %q", got, want)
	}
	eval[bool](t, ctx, `((`+x.entryJS(langsPrices, 0, "parse")+`).querySelector('.side button.fwact').click(), true)`)
	if got, want := shown(t, ctx).Address, "sheet/prices#"+goTest("parse"); got != want {
		t.Errorf("after a click on go in parse's entry of prices, the modal shows %s, want %s", got, want)
	}
}

// TestTestLanguagesGoneFold: given a base, a test's language only the base
// has folds as the test's other languages do. Here the base has audit in
// Rust alone, and the head in Go alone, with no perturbation in either
// language, so prices's base case under audit at the head has one member
// and opens no variants, while the row of looped's variants, which only
// the base has, in either language, shows for the other tests. Audit's
// entry of prices stands for that row too, once, with Rust's change over
// them all.
func TestTestLanguagesGoneFold(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withAudit(t, g, rust)
	g.Commit("audit in rust")
	h := langsToy(t)
	withoutPerturbations(t, h, lang.Go, rust)
	withAudit(t, h, lang.Go)
	becomes(t, g, h)
	page, _ := serveAt(t, g, langsAt, "HEAD")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	if got, want := x.tests(), []string{"parse", "audit", "evaluate", "evaluate-iterative"}; !slices.Equal(got, want) {
		t.Fatalf("the matrix's tests are %q, want %q", got, want)
	}
	rows := func(n int) string {
		return eval[string](t, ctx, `(`+x.rowJS(langsPrices, n)+`).querySelector('th').textContent.trim().replace(/\s+/g, ' ')`)
	}
	if got, want := []string{rows(1), rows(2)}, []string{"base", "perturbation looped go rust"}; !slices.Equal(got, want) {
		t.Fatalf("the rows under prices's are %q, want %q", got, want)
	}
	if got, want := eval[int](t, ctx, `(`+x.entryJS(langsPrices, 0, "audit")+`).rowSpan`), 3; got != want {
		t.Errorf("audit's entry of prices spans %d rows, want %d", got, want)
	}
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 0, "audit")+`).title.split('\n')[0]`),
		"prices · 2 variants (base, perturbation looped) × audit in go and rust (via parse) · go and rust differ here"; got != want {
		t.Errorf("audit's entry of prices is titled %q, want %q", got, want)
	}
	// No input has looped's row at the head, in either language, so the
	// four that had it have it only at the base.
	x.load(withMatrix(page, map[string]any{"mode": "align"}))
	options := eval[[]string](t, ctx, `[...document.querySelectorAll('select[data-f="align"] option')].map(o => o.textContent)`)
	if !slices.Contains(options, "perturbation looped (0, 4 only before)") {
		t.Errorf("the align control offers %q, want perturbation looped (0, 4 only before)", options)
	}
}

// TestTestLanguagesSplitApart: entries side by side that each show their
// languages' hypercases apart are drawn as one only where they show the same
// languages. Here zig, whose update hasn't written its sections, joins
// langsToy's tests, but runs evaluate-iterative alone of the evaluating
// tests, and Rust evaluate alone, with its sections of evaluate taken out.
// So on negative's base, evaluate and evaluate-iterative each have Go's
// hypercase, stopped at parse, and the other language's hypercase with no
// outcome: alike but for that language.
func TestTestLanguagesSplitApart(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withUnwritten(t, g)
	dropped := map[string]string{zig: "evaluate", rust: "evaluate-iterative"}
	rewriteToy(t, g, func(l string, r *registry.Registry) {
		r.Suites = slices.DeleteFunc(r.Suites, func(s registry.Suite) bool { return s.Name == dropped[l] })
	}, func(p string, a *archive.Archive) {
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatal(err)
			}
			return m.Top() == archive.Out && m.Test().Lang() == rust && (m.Test().Name() == "evaluate" || m.Test().Name() == "evaluate-iterative")
		})
	}, func(line string) bool {
		l := strings.TrimSpace(line)
		return !strings.HasSuffix(l, "#"+rustTest("evaluate")) && !strings.HasSuffix(l, "#"+rustTest("evaluate-iterative"))
	})
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	if got, want := x.signs(langsNegative, 1), "parse:[go: rust: zig:] evaluate:[go:= rust:]? evaluate-iterative:[go:= zig:]?"; got != want {
		t.Errorf("negative's base has the signs %q, want %q", got, want)
	}
	for _, tt := range []struct {
		test  string
		lines []string
	}{
		{"evaluate", []string{"go stopped at parse=", "rust no outcome"}},
		{"evaluate-iterative", []string{"go stopped at parse=", "zig no outcome"}},
	} {
		if got := x.sides(langsNegative, 1, tt.test); !slices.Equal(got, tt.lines) {
			t.Errorf("%s's entry of negative's base has the lines %q, want %q", tt.test, got, tt.lines)
		}
	}
}

// TestTestLanguagesUnlistedKind: a test's header and its popover say what
// kind of test it is by the first of its languages a registry lists it in.
// Here Go's registry lists none of langsToy's tests, whose Go sections
// stay, so each is a test no registry lists in Go, beside Rust's of its
// name, and parse is still Rust's morphism.
func TestTestLanguagesUnlistedKind(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rewriteToy(t, g, func(l string, r *registry.Registry) {
		if l == lang.Go {
			r.Morphisms, r.Suites, r.Checks = nil, nil, nil
		}
	}, func(string, *archive.Archive) {}, func(string) bool { return true })
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(page)
	if got, want := eval[string](t, ctx, `(`+headerJS("parse")+`).textContent.trim().replace(/\s+/g, ' ')`), "parse morphism go rust"; got != want {
		t.Errorf("parse's header reads %q, want %q", got, want)
	}
	eval[bool](t, ctx, `(`+headerJS("parse")+`.querySelector('button.name').click(), true)`)
	if got, want := eval[string](t, ctx, `document.querySelector('#pop h3').textContent`), "parse morphism"; got != want {
		t.Errorf("parse's popover is headed %q, want %q", got, want)
	}
}

// TestTestLanguagesPathRows: in a path's row, an entry of a test's hypercases
// shows its languages' hypercases apart where the built-in cross-check finds
// them otherwise, with its finding and its sign, as in the input's row; an
// entry of a path the test's base case doesn't take stands for no hypercase,
// and is drawn once, with no sign. Here Rust words the cycle on prices's
// looped variant otherwise, so the built-in cross-checks of evaluate and
// evaluate-iterative differ on it, and the model gives evaluate, in each
// language, a second path from the sheet corpus, direct, so prices has two
// paths to the evaluating tests, and evaluate-iterative takes the second
// alone.
func TestTestLanguagesPathRows(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rustLoopWorded(t, g)
	_, m := serveAt(t, g, langsAt, "")
	for i := range m.Tests {
		if c := &m.Tests[i]; c.ID.Name() == "evaluate" {
			c.Paths = append([]view.Path{{Corpus: "sheet", Morphisms: []string{}}}, c.Paths...)
		}
	}
	m.Matrix = view.NewMatrix(m)
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(servePage(t, m), map[string]any{"po": []string{langsPrices}}))
	if got, want := eval[string](t, ctx, `(`+x.rowJS(langsPrices, 1)+`).querySelector('th').textContent.trim()`), "path 1 of 2"; got != want {
		t.Fatalf("the row under prices's is %q, want %q", got, want)
	}
	for _, tt := range []struct {
		what  string
		row   int
		signs string
	}{
		{"the direct path's row", 1, "evaluate:[go:= rust:=]≠ evaluate-iterative:"},
		{"the row of the path via parse", 2, "evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]≠"},
	} {
		if got := x.signs(langsPrices, tt.row); got != tt.signs {
			t.Errorf("%s has the signs %q, want %q", tt.what, got, tt.signs)
		}
	}
	for _, tt := range []struct {
		test, title string
	}{
		{"evaluate", "prices × evaluate in go and rust (direct; via parse) · built-in cross-check evaluate: of 2 variants: 1 agree, 1 differ"},
		{"evaluate-iterative", "prices × evaluate-iterative in go and rust (via parse): another test of the group takes this path from the input · the same in each"},
	} {
		if got := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 1, tt.test)+`).title.split('\n')[0]`); got != tt.title {
			t.Errorf("%s's entry of the direct path's row is titled\n%q\nwant\n%q", tt.test, got, tt.title)
		}
	}
}

// TestTestLanguagesDrillLinks: a link to the popover of an input's
// hypercases under a test opens it as the page's own does, for a test only
// the base has, which it names by the test's name and language, and opens
// none for a test neither revision has. Here the base has audit in Rust
// alone, and the head has no audit.
func TestTestLanguagesDrillLinks(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withAudit(t, g, rust)
	g.Commit("audit in rust")
	becomes(t, g, langsToy(t))
	page, _ := serveAt(t, g, langsAt, "HEAD")
	ctx := tab(t)
	x := grid{t, ctx}
	for _, tt := range []struct {
		test string
		want []string
	}{
		{rustTest("audit"), []string{"prices × audit rust"}},
		{"nosuch/go", []string{}},
	} {
		x.load(withMatrix(page, map[string]any{"pop": []string{"drill", langsPrices, tt.test}}))
		if got := eval[[]string](t, ctx, `document.getElementById('pop').matches(':popover-open') ? [...document.querySelectorAll('#pop h3')].map(x => x.textContent) : []`); !slices.Equal(got, tt.want) {
			t.Errorf("the link to prices's hypercases under %s opens a popover headed %q, want %q", tt.test, got, tt.want)
		}
	}
}

// TestTestLanguagesAway: an entry whose base case shows its total and its paths
// in the rows above stands for no hypercase, so it is drawn once, with no
// sign, whatever the built-in cross-check finds of its input. Here the
// base has langsToy's perturbations and the head has none, and adds audit
// in each language, whose Rust hypercase of prices differs from Go's. So
// prices's variants only the base has open the variants of the tests that
// changed on them, but not audit's, which runs on none of them, and audit
// in each language has a second path from the sheet corpus, direct, in the
// model the test serves, so its paths open.
func TestTestLanguagesAway(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("with perturbations")
	h := langsToy(t)
	withoutPerturbations(t, h, lang.Go, rust)
	withAudit(t, h, lang.Go)
	withAudit(t, h, rust)
	rewrite(t, h, langsPrices, map[string]string{archive.InputID{}.Out(archive.NewTestID("audit", rust), "table.txt").String(): "A1 9\n"})
	becomes(t, g, h)
	_, m := serveAt(t, g, langsAt, "HEAD")
	for i := range m.Tests {
		if c := &m.Tests[i]; c.ID.Name() == "audit" {
			c.Paths = append([]view.Path{{Corpus: "sheet", Morphisms: []string{}}}, c.Paths...)
		}
	}
	m.Matrix = view.NewMatrix(m)
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(servePage(t, m), map[string]any{"vo": []string{langsPrices}, "po": []string{langsPrices}}))
	if got, want := eval[string](t, ctx, `(`+x.rowJS(langsPrices, 3)+`).querySelector('th').textContent.trim().replace(/\s+/g, ' ')`), "perturbation looped go rust"; got != want {
		t.Fatalf("the fourth row under prices's is %q, want %q", got, want)
	}
	if got, want := x.signs(langsPrices, 0), "parse: evaluate:= evaluate-iterative:= audit:[go: rust:]≠"; got != want {
		t.Errorf("prices's row has the signs %q, want %q", got, want)
	}
	if got, want := x.signs(langsPrices, 3), "parse: evaluate: evaluate-iterative: audit:"; got != want {
		t.Errorf("the row of looped's variants has the signs %q, want %q", got, want)
	}
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 3, "audit")+`).title`),
		"prices · 2 variants (perturbation looped, base) × audit in go and rust (direct; via parse): its total and its paths are above · the same in each"; got != want {
		t.Errorf("audit's entry of the variants is titled\n%q\nwant\n%q", got, want)
	}
}

// TestTestLanguagesDeclined: where each language's perturbation of one name
// declines an input, for one reason, the row of their variants shows as
// one entry under the tests, drawn once, which names, under each test,
// every language whose line it shows. Here each language's looped declines
// prices, so looped's row shows one entry under the three tests, and its
// header, muted, names each language with no input to open, titled with
// why.
func TestTestLanguagesDeclined(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rewriteToy(t, g, func(string, *registry.Registry) {}, func(p string, a *archive.Archive) {
		if p != langsPrices {
			return
		}
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatal(err)
			}
			return m.Input().Kind() == archive.Perturbation
		})
		for _, l := range []string{lang.Go, rust} {
			a.Sections = append(a.Sections, archive.Section{Name: archive.PerturbationID("looped", l).Section(archive.Declined).String(), Data: []byte("the sheet has no formula to loop\n")})
		}
	}, func(line string) bool { return !strings.HasPrefix(line, "sheet/prices/perturbation/") })
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	if got, want := eval[[]any](t, ctx, `((td) => [td.rowSpan, td.colSpan, td.title])(`+x.entryJS(langsPrices, 2, "parse")+`)`),
		[]any{1.0, 3.0, "prices · perturbation looped × 3 tests (parse in go and rust, evaluate in go and rust, evaluate-iterative in go and rust) · the same in each"}; !reflect.DeepEqual(got, want) {
		t.Errorf("the entry of the declined variants spans and is titled %v, want %v", got, want)
	}
	if got, want := eval[[]string](t, ctx, `((th) => [th.className, ...[...th.querySelectorAll(':scope > button.fwact, :scope > .fw.lang')].map(e => e.tagName + ' ' + e.textContent + ': ' + e.title)])(`+x.rowJS(langsPrices, 2)+`.querySelector('th'))`),
		[]string{"rh lvl1 declined", "SPAN go: perturbation looped/go: it declined the base", "SPAN rust: perturbation looped/rust: it declined the base"}; !slices.Equal(got, want) {
		t.Errorf("the header of looped's row is %q, want %q", got, want)
	}
}

// TestTestLanguagesMergedSigns: in a split entry under several tests, a
// registered cross-check's sign is on the line of the language whose tests
// it names, under whichever of the entry's tests they are. Here audit runs
// in both languages, and Rust's audit, evaluate and evaluate-iterative have
// no hypercase of negative's base, so the three tests' entries there split
// alike, Go's stopped at parse, Rust's with no outcome, and show as one,
// under audit first, while Go's evaluators-agree names evaluate and
// evaluate-iterative.
func TestTestLanguagesMergedSigns(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withAudit(t, g, lang.Go)
	withAudit(t, g, rust)
	rewriteToy(t, g, func(string, *registry.Registry) {}, func(p string, a *archive.Archive) {
		if p != langsNegative {
			return
		}
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatal(err)
			}
			return m.Top() == archive.Out && m.Input() == archive.InputID{} && m.Test().Lang() == rust && m.Test().Name() != "parse"
		})
	}, func(line string) bool {
		l := strings.TrimSpace(line)
		return !strings.HasPrefix(l, "sheet/negative#") || !strings.HasSuffix(l, "/"+rust)
	})
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	if got, want := x.signs(langsNegative, 1), "parse:[go: rust:] audit+evaluate+evaluate-iterative:[go:= rust:]???"; got != want {
		t.Errorf("negative's base has the signs %q, want %q", got, want)
	}
}

// TestTestLanguagesUnrecordedPaths: where some test of a group records no
// path from a corpus, the group's paths from it are unknown, and an
// entry's title names none. Here the model evaluate-iterative serves
// records no path from the sheet corpus in either language.
func TestTestLanguagesUnrecordedPaths(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	_, m := serveAt(t, g, langsAt, "")
	for i := range m.Tests {
		if c := &m.Tests[i]; c.ID.Name() == "evaluate-iterative" {
			c.Paths = slices.DeleteFunc(c.Paths, func(p view.Path) bool { return p.Corpus == "sheet" })
		}
	}
	m.Matrix = view.NewMatrix(m)
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(servePage(t, m))
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 0, "evaluate")+`).title`), "prices × evaluate in go and rust: 2 hypercases · the same in each"; got != want {
		t.Errorf("evaluate's entry of prices is titled %q, want %q", got, want)
	}
}

// TestTestLanguagesNotTakenWords: an entry of a path a test's hypercase
// doesn't take says who takes it, another test of the group and the test
// in another language both, where both do. Here, in the model the test
// serves, Rust's evaluate and Go's evaluate-iterative have a second path
// from the sheet corpus, direct, which Go's evaluate doesn't take.
func TestTestLanguagesNotTakenWords(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	_, m := serveAt(t, g, langsAt, "")
	for i := range m.Tests {
		if c := &m.Tests[i]; c.ID == archive.NewTestID("evaluate", rust) || c.ID == archive.NewTestID("evaluate-iterative", lang.Go) {
			c.Paths = append([]view.Path{{Corpus: "sheet", Morphisms: []string{}}}, c.Paths...)
		}
	}
	m.Matrix = view.NewMatrix(m)
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(servePage(t, m), map[string]any{"po": []string{langsPrices}}))
	if got, want := eval[string](t, ctx, `(`+x.rowJS(langsPrices, 1)+`).querySelector('th').textContent.trim()`), "path 1 of 2"; got != want {
		t.Fatalf("the row under prices's is %q, want %q", got, want)
	}
	if got, want := x.sides(langsPrices, 1, "evaluate")[0], "go direct another test’s, another language’s"; got != want {
		t.Errorf("evaluate's entry of the direct path's row has Go's line %q, want %q", got, want)
	}
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 1, "evaluate")+`).querySelector('.side').title`),
		"go: another test of the group takes this path from the input, and the test takes this path from the input in another language"; got != want {
		t.Errorf("Go's line of evaluate's entry of the direct path's row is titled %q, want %q", got, want)
	}
}

// TestTestLanguagesSince: given a base, a test's header names each of its
// languages, and shades one only one revision has, titled so; the entries
// of a test a language joined or left show that language's line apart,
// with its change. Here zig, whose update hasn't written its sections,
// joins langsToy's tests at the head, and in a second repository leaves
// them, as the input costs joins the sheet corpus: zig has no hypercase of
// costs at either revision, so the entries of costs and their titles have
// Go and Rust alone. In a third, Rust leaves every test, and the legend
// still says what a line of each language is.
func TestTestLanguagesSince(t *testing.T) {
	t.Parallel()
	ctx := tab(t)
	x := grid{t, ctx}
	// chips are the languages evaluate's header names, each with its
	// shade and its title, up to the subject of a commit it names.
	chips := func() []string {
		return eval[[]string](t, ctx, `[...`+headerJS("evaluate")+`.querySelectorAll(':scope > .fw.lang')].map(x => x.textContent + (x.classList.contains('dl-add') ? ' added' : x.classList.contains('dl-del') ? ' removed' : '') + (x.title ? ': ' + x.title.replace(/ · .*/, '') : ''))`)
	}
	lane := func(archive, test, l string) string {
		return eval[string](t, ctx, `(() => { const s = [...(`+x.entryJS(archive, 0, test)+`).querySelectorAll('.side')].find(s => s.firstElementChild.textContent === `+jsString(l)+`); return s ? s.title : 'no line'; })()`)
	}

	g := langsToy(t)
	g.Commit("go and rust")
	withUnwritten(t, g)
	page, _ := serveAt(t, g, langsAt, "HEAD")
	x.load(page)
	if got, want := chips(), []string{"go", "rust", "zig added: only the files on disk have it"}; !slices.Equal(got, want) {
		t.Errorf("where zig joins, evaluate's header names the languages %q, want %q", got, want)
	}
	if got := lane(langsPrices, "evaluate", zig); !strings.HasPrefix(got, "zig: ") {
		t.Errorf("where zig joins, evaluate's entry of prices has zig's line titled %q, want one", got)
	}

	g = langsToy(t)
	zigFiles := withUnwritten(t, g)
	g.Commit("go, rust and zig")
	g.Remove(zigFiles...)
	costs := langsAt + "/testdata/sheet/costs.txtar"
	write(t, g, map[string]string{costs: string(merged(t, g, langsPrices))})
	page, _ = serveAt(t, g, langsAt, "HEAD")
	x.load(page)
	if got, want := chips(), []string{"go", "rust", "zig removed: only HEAD"}; !slices.Equal(got, want) {
		t.Errorf("where zig leaves, evaluate's header names the languages %q, want %q", got, want)
	}
	if got := lane(langsPrices, "evaluate", zig); !strings.HasPrefix(got, "zig: only before has this test") {
		t.Errorf("where zig leaves, evaluate's entry of prices has zig's line titled %q, want it to say only before has the test", got)
	}
	if got, want := eval[string](t, ctx, `(`+x.entryJS(costs, 0, "evaluate")+`).title.split(' (')[0]`), "costs × evaluate in go and rust"; got != want {
		t.Errorf("where zig leaves as costs joins, evaluate's entry of costs is titled %q, want %q", got, want)
	}

	g = langsToy(t)
	g.Commit("go and rust")
	withoutLang(t, g, rust)
	page, _ = serveAt(t, g, langsAt, "HEAD")
	x.load(page)
	if got, want := x.sides(langsPrices, 0, "evaluate")[1], "rust −2"; got != want {
		t.Errorf("where rust leaves, evaluate's entry of prices has the line %q, want %q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#legend li')].filter(li => li.querySelector('.key .fw.lang')).map(li => li.textContent)`),
		[]string{"go a line of each of a test’s languages, as go and rust, where their hypercases of the input differ, a gap marks one, or the cross-checks each language registers mark them otherwise; where they agree, the entry shows once"}; !slices.Equal(got, want) {
		t.Errorf("where rust leaves, the legend says of the languages' lines %q, want %q", got, want)
	}
}

// TestTestLanguagesOtherVariants: a test has no member on a variant
// another language's perturbation makes, as no test runs on another
// language's variant, so the variant's change is none of the test's, and
// the to-do lists list no hypercase of it. Here zig, whose update hasn't
// written its sections, joins langsToy's tests at the head, so its
// looped's variant of prices is missing: Go's and Rust's evaluate changed
// nowhere, and their lines of prices show no change, while zig's line
// shows zig's own: prices's base, on which zig's evaluate has no outcome.
func TestTestLanguagesOtherVariants(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("go and rust")
	withUnwritten(t, g)
	page, m := serveAt(t, g, langsAt, "HEAD")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(page)
	if got, want := x.sides(langsPrices, 0, "evaluate"), []string{"go 2=", "rust 2=", "zig ~"}; !slices.Equal(got, want) {
		t.Errorf("evaluate's entry of prices has the lines %q, want %q", got, want)
	}
	langOf := map[string]string{} // each perturbation's variant's language, by its input
	for _, rg := range m.Matrix.Rows {
		for _, in := range rg.Inputs {
			for _, v := range in.Variants {
				if v.Kind == view.PerturbationVariant {
					langOf[v.Input] = v.Lang
				}
			}
		}
	}
	for _, l := range m.Todo.Lists {
		for _, tg := range l.Groups {
			for _, c := range tg.Hypercases {
				if vl, ok := langOf[c.Input]; ok && c.Test != "" && !strings.HasSuffix(c.Test, "/"+vl) {
					t.Errorf("the to-do list %s lists %s × %s", l.Kind, c.Input, c.Test)
				}
			}
		}
	}
}

// TestTestLanguagesLineSwitch: a split entry's line's language opens its
// language's hypercase as a click on the entry would, by the click switch, were that
// language the entry's only one. Here Go's looped declines prices, so Go's
// parse has prices's one hypercase and a variant that declined: under drill its
// line's language opens that hypercase, as a click on a base case of one hypercase
// among variants that made none does, and under expand, where the base case expands
// its variants, it opens none. In a second repository Go's parse has no outcome
// on its looped's variant of prices, so under drill too its line's language
// opens none, as a click lists the members.
func TestTestLanguagesLineSwitch(t *testing.T) {
	t.Parallel()
	ofGoLooped := func(name string) bool {
		m, err := archive.ParseMember(name)
		if err != nil {
			t.Fatal(err)
		}
		return m.Input() == archive.PerturbationID("looped", lang.Go)
	}
	ctx := tab(t)
	x := grid{t, ctx}
	// labels are the tags of the languages of parse's entry of prices,
	// each with the hypercase it opens, if it opens one.
	labels := func() []string {
		return eval[[]string](t, ctx, `[...(`+x.entryJS(langsPrices, 0, "parse")+`).querySelectorAll('.side')].map(s => s.firstElementChild.tagName + (s.firstElementChild.dataset.open ? ' ' + JSON.parse(s.firstElementChild.dataset.open)[2] : ''))`)
	}

	g := langsToy(t)
	rewriteToy(t, g, func(string, *registry.Registry) {}, func(p string, a *archive.Archive) {
		if p != langsPrices {
			return
		}
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool { return ofGoLooped(sec.Name) })
		a.Sections = append(a.Sections, archive.Section{Name: archive.PerturbationID("looped", lang.Go).Section(archive.Declined).String(), Data: []byte("the sheet has no formula to loop\n")})
	}, func(line string) bool { return !strings.HasPrefix(line, "sheet/prices/perturbation/looped/go") })
	page, _ := serveAt(t, g, langsAt, "")
	for _, tt := range []struct {
		click string
		want  []string
	}{
		{"drill", []string{"BUTTON " + goTest("parse"), "SPAN"}},
		{"expand", []string{"SPAN", "SPAN"}},
	} {
		x.load(withMatrix(page, map[string]any{"click": tt.click}))
		if got := labels(); !slices.Equal(got, tt.want) {
			t.Errorf("with Go's looped declined, under %s, the languages of parse's entry of prices are %q, want %q", tt.click, got, tt.want)
		}
	}

	g = langsToy(t)
	rewriteToy(t, g, func(string, *registry.Registry) {}, func(p string, a *archive.Archive) {
		if p != langsPrices {
			return
		}
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatal(err)
			}
			return ofGoLooped(sec.Name) && m.Test() == archive.NewTestID("parse", lang.Go)
		})
	}, func(string) bool { return true })
	page, _ = serveAt(t, g, langsAt, "")
	x.load(withMatrix(page, map[string]any{"click": "drill"}))
	if got, want := labels(), []string{"SPAN", "SPAN"}; !slices.Equal(got, want) {
		t.Errorf("with no outcome of Go's parse on Go's looped variant, under drill, the languages of parse's entry of prices are %q, want %q", got, want)
	}
}

// TestTestLanguagesLink: a link whose matrix state asks for a click on a
// hypercase of a test several languages run clicks that language's part of the
// test's entry, as a click on the entry would, were that language the entry's
// only one. Here langsToy has no perturbation, so each hypercase is the input's
// one hypercase: evaluate's entry of prices is drawn once, as Go's, and the link to
// Rust's hypercase opens Rust's hypercase; parse's entry of negative is split, and
// the link to Rust's opens Rust's hypercase. In a second repository, langsToy with
// its perturbations, under drill, Rust's parse has two hypercases of prices, so the
// link to it lists Rust's members alone, and under expand opens prices's
// variants.
func TestTestLanguagesLink(t *testing.T) {
	t.Parallel()
	act := func(page, archive, test, click string) string {
		return withMatrix(page, map[string]any{"click": click, "act": map[string]any{"hypercase": []string{archive, test}}})
	}
	g := langsToy(t)
	withoutPerturbations(t, g, lang.Go, rust)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	for _, tt := range []struct {
		what, archive, test string
		lines               int
	}{
		{"evaluate's entry of prices, drawn once", langsPrices, "evaluate", 0},
		{"parse's entry of negative, split", langsNegative, "parse", 2},
	} {
		x.load(page)
		if got := len(x.sides(tt.archive, 0, tt.test)); got != tt.lines {
			t.Fatalf("%s has %d lines, want %d", tt.what, got, tt.lines)
		}
		x.load(act(page, tt.archive, rustTest(tt.test), "expand"))
		in := strings.TrimSuffix(strings.TrimPrefix(tt.archive, langsAt+"/testdata/"), ".txtar")
		if got, want := shown(t, ctx).Address, in+"#"+rustTest(tt.test); got != want {
			t.Errorf("a link asking for a click on Rust's hypercase in %s opens %q, want %q", tt.what, got, want)
		}
	}

	g = langsToy(t)
	page, _ = serveAt(t, g, langsAt, "")
	x.load(act(page, langsPrices, rustTest("parse"), "drill"))
	if got, want := eval[[]string](t, ctx, `document.getElementById('pop').matches(':popover-open') ? [...document.querySelectorAll('#pop h3')].map(x => x.textContent) : []`), []string{"prices × parse rust"}; !slices.Equal(got, want) {
		t.Errorf("under drill, a link asking for a click on prices's hypercase of parse in Rust opens a popover headed %q, want %q", got, want)
	}
	x.load(act(page, langsPrices, rustTest("parse"), "expand"))
	k, _ := json.Marshal(langsPrices)
	if !eval[bool](t, ctx, `document.querySelector(`+jsString(`#matrix button[data-act="vo"][data-k='`+string(k)+`']`)+`).classList.contains('open')`) {
		t.Errorf("under expand, a link asking for a click on prices's hypercase of parse in Rust leaves prices's variants closed, want them open")
	}
}

// TestTestLanguagesOpensApart: an entry is drawn once only where a click on
// each language's part opens a hypercase alike. Here Rust's evaluate, stopped at
// parse on negative's base, has a file an earlier run left, so its hypercase opens,
// while Go's, stopped there too, with no file, doesn't. Rust's
// evaluate-iterative has the file too, so each language's evaluators-agree
// agrees. The built-in cross-check of evaluate finds the two hypercases differ, so
// it splits the entry. In a second repository Go's registry lists neither
// evaluate nor evaluators-agree, which compared it, so no update writes Go's
// files of evaluate: the view lists a problem for each, and leaves them out,
// and evaluate's entry of negative's base is Rust's alone, stopped at parse,
// and opens Rust's hypercase.
func TestTestLanguagesOpensApart(t *testing.T) {
	t.Parallel()
	ctx := tab(t)
	x := grid{t, ctx}
	leftByRun := func(p string, a *archive.Archive) {
		if p == langsNegative {
			for _, test := range []string{"evaluate", "evaluate-iterative"} {
				a.Sections = append(a.Sections, archive.Section{Name: "out/" + rustTest(test) + "/stdout.txt", Data: []byte("left by an earlier run\n")})
			}
		}
	}
	// lines gives each line of evaluate's entry of negative's base: its
	// language, with the hypercase it opens, if it opens one, and its words,
	// less its signs.
	lines := func(entry string) []string {
		return eval[[]string](t, ctx, `[...(`+entry+`).querySelectorAll('.side')].map(s => s.firstElementChild.tagName + (s.firstElementChild.dataset.open ? ' ' + JSON.parse(s.firstElementChild.dataset.open)[2] : '') + ': ' + [...s.childNodes].filter(n => !(n.classList && n.classList.contains('lks'))).map(n => n.textContent).join('').trim().replace(/\s+/g, ' '))`)
	}

	g := langsToy(t)
	rewriteToy(t, g, func(string, *registry.Registry) {}, leftByRun, func(string) bool { return true })
	page, _ := serveAt(t, g, langsAt, "")
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	entry := x.entryJS(langsNegative, 1, "evaluate")
	const title = "negative · base × evaluate in go and rust (via parse) · built-in cross-check evaluate: evaluate/go and evaluate/rust differ for sheet/negative: stdout.txt"
	if got := eval[string](t, ctx, `(`+entry+`).title.split('\n')[0]`); got != title {
		t.Errorf("with evaluate listed in each language, evaluate's entry of negative's base is titled\n%q\nwant\n%q", got, title)
	}
	if got, want := lines(entry), []string{"SPAN: go stopped at parse", "BUTTON " + rustTest("evaluate") + ": rust stopped at parse"}; !slices.Equal(got, want) {
		t.Errorf("with evaluate listed in each language, evaluate's entry of negative's base has the lines %q, want %q", got, want)
	} else {
		eval[bool](t, ctx, `((`+entry+`).querySelectorAll('.side')[1].querySelector('button.fwact').click(), true)`)
		if got, want := shown(t, ctx).Address, "sheet/negative#"+rustTest("evaluate"); got != want {
			t.Errorf("with evaluate listed in each language, after a click on rust in evaluate's entry of negative's base, the modal shows %s, want %s", got, want)
		}
	}

	g = langsToy(t)
	rewriteToy(t, g, func(l string, r *registry.Registry) {
		if l == lang.Go {
			r.Suites = slices.DeleteFunc(r.Suites, func(s registry.Suite) bool { return s.Name == "evaluate" })
			r.Checks = slices.DeleteFunc(r.Checks, func(c registry.Check) bool { return c.Name == "evaluators-agree" })
		}
	}, leftByRun, func(string) bool { return true })
	pkg, err := introot.ParsePackage(langsAt)
	if err != nil {
		t.Fatal(err)
	}
	goDir := registry.DirOf(lang.Go, pkg)
	if err := os.Remove(filepath.Join(g.Dir, filepath.FromSlash(goDir), "checks", "evaluators-agree.txt")); err != nil {
		t.Fatal(err)
	}
	var unwritten []string
	for p, data := range treeOf(t, g) {
		if _, ok := subtree.ArchiveOf(path.Base(p)); !ok || !strings.HasPrefix(p, goDir+"/") {
			continue
		}
		ms, err := subtree.Unpack([]byte(data))
		if err != nil {
			t.Fatal(err)
		}
		for _, m := range ms {
			if strings.Contains("/"+m.Name, "/out/evaluate/") {
				unwritten = append(unwritten, p+"/"+m.Name)
			}
		}
	}
	if len(unwritten) == 0 {
		t.Fatalf("%s has no member of Go's evaluate", goDir)
	}
	page, m := serveAt(t, g, langsAt, "")
	const says = "no update writes the member, by what the registries say, so the view leaves it out"
	var reported []string
	for _, p := range m.Problems {
		if strings.Contains(p.Msg, says) {
			reported = append(reported, p.Where)
		} else {
			t.Errorf("with evaluate unlisted in Go, the view has the problem %+v, want only problems of Go's files of evaluate", p)
		}
	}
	slices.Sort(unwritten)
	slices.Sort(reported)
	if !slices.Equal(reported, unwritten) {
		t.Errorf("with evaluate unlisted in Go, the view lists a problem, %q, at\n%s\nwant one at each of Go's files of evaluate:\n%s", says, strings.Join(reported, "\n"), strings.Join(unwritten, "\n"))
	}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	entry = x.entryJS(langsNegative, 1, "evaluate")
	const rustTitle = "negative · base × evaluate in rust (via parse)"
	if got := eval[string](t, ctx, `(`+entry+`).title.split('\n')[0]`); got != rustTitle {
		t.Errorf("with evaluate unlisted in Go, evaluate's entry of negative's base is titled\n%q\nwant Rust's alone,\n%q", got, rustTitle)
	}
	if got, want := eval[string](t, ctx, `(`+entry+`).querySelector('.lkb').textContent.trim().replace(/\s+/g, ' ')`), "stopped at parse"; got != want {
		t.Errorf("with evaluate unlisted in Go, evaluate's entry of negative's base says %q, want %q", got, want)
	}
	eval[bool](t, ctx, `((`+entry+`).click(), true)`)
	if got, want := shown(t, ctx).Address, "sheet/negative#"+rustTest("evaluate"); got != want {
		t.Errorf("with evaluate unlisted in Go, after a click on evaluate's entry of negative's base, the modal shows %s, want %s", got, want)
	}
}

// TestTestLanguagesNotTakenGap: a line of an entry of a path that a language's
// hypercase doesn't take stands for no hypercase, so what the built-in cross-check
// finds leaves it out, as the entry's signs do: a gap that marks that
// language's hypercase of the input doesn't make the line say not compared, nor the
// title say the cross-check leaves the language out. Here langsToy has no
// perturbation, a gap marks Go's evaluate's hypercase of prices, and, in the model
// the test serves, Rust's evaluate and Go's evaluate-iterative have a second
// path from the sheet corpus, direct, which Go's evaluate doesn't take. In
// prices's own row, which stands for Go's hypercase, Go's line says not compared.
func TestTestLanguagesNotTakenGap(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withoutPerturbations(t, g, lang.Go, rust)
	rewriteToy(t, g, func(string, *registry.Registry) {}, func(p string, a *archive.Archive) {
		if p == langsPrices {
			a.Sections = append(a.Sections, archive.Section{Name: archive.Gaps, Data: []byte(goTest("evaluate") + " Go's evaluate is wrong on prices. Waits on sheets#3.\n")})
		}
	}, func(string) bool { return true })
	_, m := serveAt(t, g, langsAt, "")
	for i := range m.Tests {
		if c := &m.Tests[i]; c.ID == archive.NewTestID("evaluate", rust) || c.ID == archive.NewTestID("evaluate-iterative", lang.Go) {
			c.Paths = append([]view.Path{{Corpus: "sheet", Morphisms: []string{}}}, c.Paths...)
		}
	}
	m.Matrix = view.NewMatrix(m)
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(servePage(t, m), map[string]any{"po": []string{langsPrices}}))
	for _, tt := range []struct {
		what  string
		row   int
		lines []string
		title string
	}{
		{"the direct path's row", 1, []string{"go direct another test’s, another language’s", "rust 1="}, "prices × evaluate in go and rust (via parse) · go and rust differ here"},
		{"prices's row", 0, []string{"go 1 not compared=", "rust 1="}, "prices × evaluate in go and rust (via parse) · the built-in cross-check leaves out go, as a gap marks its hypercase, or its variant"},
	} {
		if got := x.sides(langsPrices, tt.row, "evaluate"); !slices.Equal(got, tt.lines) {
			t.Errorf("evaluate's entry of %s has the lines %q, want %q", tt.what, got, tt.lines)
		}
		if got := eval[string](t, ctx, `(`+x.entryJS(langsPrices, tt.row, "evaluate")+`).title.split('\n')[0]`); got != tt.title {
			t.Errorf("evaluate's entry of %s is titled\n%q\nwant\n%q", tt.what, got, tt.title)
		}
	}
}

// TestTestLanguagesOwnCrossChecksApart: where the cross-checks of one name that
// each language registers mark the languages' hypercases otherwise, the entry shows
// each language's hypercase on a line of its own, with its own cross-check's sign,
// though the built-in cross-check finds the hypercases alike. Here Go's
// evaluate-iterative totals prices otherwise, so Go's evaluators-agree differs
// on prices's base and Rust's agrees, and evaluate's languages agree there:
// with prices's variants open, evaluate's entry of the base shows Go's line
// with ≠ and Rust's with =, and its title says why. evaluate-iterative's
// languages differ there, so its entry shows each language's line, and the
// built-in cross-check's sign.
func TestTestLanguagesOwnCrossChecksApart(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rewrite(t, g, langsPrices, map[string]string{
		archive.InputID{}.Out(archive.NewTestID("evaluate-iterative", lang.Go), "table.txt").String(): "  |    A    |    B    |\n--+---------+---------+\n1 | 4       | 6       |\n2 | 11      |         |\n",
	})
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	if got, want := x.signs(langsPrices, 1), "parse: evaluate:[go:≠ rust:=] evaluate-iterative:[go:≠ rust:=]≠"; got != want {
		t.Errorf("prices's base has the signs %q, want %q", got, want)
	}
	if got, want := eval[string](t, ctx, `(`+x.entryJS(langsPrices, 1, "evaluate")+`).title.split('\n')[0]`), "prices · base × evaluate in go and rust (via parse) · the cross-checks each language registers mark its hypercase otherwise"; got != want {
		t.Errorf("evaluate's entry of prices's base is titled\n%q\nwant\n%q", got, want)
	}
}

// TestSplitEntryGutter: in an entry that shows its languages' hypercases
// apart, each line's language is a word as wide as the gutter the page
// measures as it loads, --lang-w: the widest of its languages' names, as
// the lines set them, or the stylesheet's --lang-w where that is wider, so
// every name is drawn whole. Its name is centered, a rule right of the
// words runs down the entry's lines unbroken, and a line that wraps wraps
// right of the rule. A language's word in a test's header, which is bold,
// keeps the width of its name. How wide a name is depends on the browser's
// fonts, so the test compares what the page measures with each other, and
// never a width with a number of its own. Here zig, whose update hasn't
// written its sections, joins langsToy's tests, so parse's entry of
// negative's base shows go, rust and zig apart; and then typescript, a
// name longer than go's, does.
func TestSplitEntryGutter(t *testing.T) {
	t.Parallel()
	type line struct {
		Lang   string  `json:"lang"`
		Width  float64 `json:"width"`
		Name   float64 `json:"name"` // the width of the language's name, as the line sets it
		Whole  bool    `json:"whole"`
		Align  string  `json:"align"`
		Rule   string  `json:"rule"`
		Before float64 `json:"before"` // from the chip's right to the rule
		After  float64 `json:"after"`  // from the rule's right to the line's words
		Top    float64 `json:"top"`
		Bottom float64 `json:"bottom"`
		RuleY  string  `json:"ruleY"`
	}
	lines := func(ctx context.Context, x grid) []line {
		t.Helper()
		return eval[[]line](t, ctx, `[...(`+x.entryJS(langsNegative, 1, "parse")+`).querySelectorAll('.side')].map(s => {
			const chip = s.firstElementChild, c = chip.getBoundingClientRect(), r = s.getBoundingClientRect(), b = getComputedStyle(s, '::before');
			const rule = r.left + parseFloat(b.left), words = chip.nextElementSibling.getBoundingClientRect();
			const name = document.createRange();
			name.selectNodeContents(chip);
			return { lang: chip.textContent, width: c.width, name: name.getBoundingClientRect().width, whole: chip.scrollWidth <= chip.clientWidth, align: getComputedStyle(chip).textAlign, rule: b.borderLeftWidth + ' ' + b.borderLeftStyle,
				before: rule - c.right, after: words.left - rule - parseFloat(b.borderLeftWidth), top: r.top, bottom: r.bottom, ruleY: b.top + ' ' + b.bottom };
		})`)
	}
	// header is the width of each language's word in parse's header, and
	// the width of its name there.
	type word struct {
		Width float64 `json:"width"`
		Name  float64 `json:"name"`
	}
	header := func(ctx context.Context) map[string]word {
		t.Helper()
		return eval[map[string]word](t, ctx, `Object.fromEntries([...`+headerJS("parse")+`.querySelectorAll(':scope > .fw.lang')].map(x => {
			const name = document.createRange();
			name.selectNodeContents(x);
			return [x.textContent, { width: x.getBoundingClientRect().width, name: name.getBoundingClientRect().width }];
		}))`)
	}
	// gutter is the gutter's width the page measured, and the stylesheet's.
	gutter := func(ctx context.Context) (float64, float64) {
		t.Helper()
		w := eval[[]float64](t, ctx, `[getComputedStyle(document.documentElement).getPropertyValue('--lang-w'), [...document.styleSheets].flatMap(s => [...s.cssRules]).find(r => r.selectorText === ':root' && r.style.getPropertyValue('--lang-w')).style.getPropertyValue('--lang-w')].map(parseFloat)`)
		return w[0], w[1]
	}
	check := func(what string, ctx context.Context, x grid, langs []string) float64 {
		t.Helper()
		measured, sheet := gutter(ctx)
		got := lines(ctx, x)
		want := sheet
		for _, l := range got {
			want = max(want, math.Ceil(l.Name))
		}
		if measured != want {
			t.Errorf("%s: the page measures the gutter %gpx wide, want %gpx: the stylesheet's %gpx, or the widest of the lines' names %+v, rounded up", what, measured, want, sheet, got)
		}
		var names []string
		for i, l := range got {
			names = append(names, l.Lang)
			if l.Width != measured || !l.Whole || l.Name > l.Width || l.Align != "center" || l.Rule != "2px solid" || l.RuleY != "0px 0px" || l.Before <= 0 || l.After <= 0 {
				t.Errorf("%s: %s's line is %+v, want its word as wide as the gutter, %gpx, its name whole and centered, and a 2px solid rule from its top to its bottom, apart from the word and the line's other words", what, l.Lang, l, measured)
			}
			if i > 0 && got[i-1].Bottom != l.Top {
				t.Errorf("%s: %s's line starts at %g, and the line above ends at %g, so the rule breaks between them", what, l.Lang, l.Top, got[i-1].Bottom)
			}
		}
		if !slices.Equal(names, langs) {
			t.Errorf("%s: the lines are %q, want %q", what, names, langs)
		}
		return measured
	}

	g := langsToy(t)
	withUnwritten(t, g)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	check("go, rust and zig", ctx, x, []string{"go", "rust", "zig"})
	// zig's line, narrowed until its words have a pixel's width beside the
	// gutter, wraps them right of the rule: its words, no outcome, are
	// plain text, which wraps as text does.
	wrap := eval[[]float64](t, ctx, `(() => {
		const s = [...(`+x.entryJS(langsNegative, 1, "parse")+`).querySelectorAll('.side')].find(s => s.firstElementChild.textContent === 'zig');
		s.style.width = (parseFloat(getComputedStyle(s).paddingLeft) + 1) + 'px';
		const b = getComputedStyle(s, '::before'), rule = s.getBoundingClientRect().left + parseFloat(b.left) + parseFloat(b.borderLeftWidth);
		const range = document.createRange();
		range.setStartAfter(s.firstElementChild);
		range.setEndAfter(s.lastChild);
		const boxes = [...range.getClientRects()].filter(r => r.width > 0);
		return [new Set(boxes.map(r => Math.round(r.top))).size, Math.min(...boxes.map(r => r.left)) - rule];
	})()`)
	if wrap[0] < 2 || wrap[1] <= 0 {
		t.Errorf("zig's line, narrowed, has words on %g lines, the leftmost %gpx right of the rule; want two lines or more, each right of the rule", wrap[0], wrap[1])
	}

	g = langsToy(t)
	const long = "typescript"
	withUnwrittenAs(t, g, long)
	page, _ = serveAt(t, g, langsAt, "")
	x.load(withMatrix(page, map[string]any{"vo": []string{langsNegative}}))
	measured := check("go, rust and "+long, ctx, x, []string{"go", "rust", long})
	// Each language's word in the header is its name's width, not the
	// gutter's, so go's is narrower than typescript's, a longer name, and
	// narrower than the gutter.
	h := header(ctx)
	for _, l := range []string{"go", "rust", long} {
		if h[l].Width != h[l].Name {
			t.Errorf("parse's header has %s's word %gpx wide, want its name's width, %gpx", l, h[l].Width, h[l].Name)
		}
	}
	if h["go"].Width >= h[long].Width || h["go"].Width >= measured {
		t.Errorf("parse's header has its languages' words %v wide, and the gutter is %gpx; want go's narrower than %s's, and than the gutter", h, measured, long)
	}
}

// TestEntrySignsCentered: an entry's signs stand at its right, centered
// against the whole entry, whether it shows its languages' hypercases apart or
// once. Here rustLoopWorded makes evaluate's languages differ on prices's
// looped variants, so evaluate's entry of prices's row shows go and rust
// apart, with the built-in cross-check's ≠, and its entry of negative's
// row shows them once, with =.
func TestEntrySignsCentered(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rustLoopWorded(t, g)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(page)
	for archive, want := range map[string]string{
		langsPrices:   "parse: evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]≠",
		langsNegative: "parse:[go: rust:] evaluate:= evaluate-iterative:=",
	} {
		if got := x.signs(archive, 0); got != want {
			t.Fatalf("%s's signs are %q, want %q", archive, got, want)
		}
		got := eval[[]float64](t, ctx, `(() => {
			const td = `+x.entryJS(archive, 0, "evaluate")+`, lks = td.querySelector(':scope > .lks, :scope > .lkw > .lks').getBoundingClientRect();
			const body = [...(td.querySelector(':scope > .lkw > .lkb') || td).children].filter(e => !e.matches('.lks')).map(e => e.getBoundingClientRect());
			const top = Math.min(...body.map(r => r.top)), bottom = Math.max(...body.map(r => r.bottom));
			return [(lks.top + lks.bottom) / 2 - (top + bottom) / 2, lks.left - Math.max(...body.map(r => r.right))];
		})()`)
		if math.Abs(got[0]) > 1 || got[1] < 0 {
			t.Errorf("evaluate's entry of %s has its signs %gpx below its middle and %gpx right of its words; want them at its middle, right of its words", archive, got[0], got[1])
		}
	}
}

// TestLegendLayout: each of the legend's entries keeps its key, its term
// and its words apart, a wide key such as not compared's included; the
// words of a group's entries start at one place, a language's line's
// included, which has no term; and they wrap within the page, however
// wide the page is. langsToy's legend explains a language's line.
func TestLegendLayout(t *testing.T) {
	t.Parallel()
	page, _ := serveAt(t, langsToy(t), langsAt, "")
	for _, width := range []int64{1400, 900} {
		ctx := tabSized(t, width, 900)
		do(t, ctx, load(page), chromedp.WaitReady(`#legend li`))
		type entry struct {
			Group   string  `json:"group"`
			Text    string  `json:"text"`
			Overlap float64 `json:"overlap"` // how far a part runs into the next one, at most
			Words   float64 `json:"words"`   // where its words start
			Past    float64 `json:"past"`    // how far its words run past the page
		}
		got := eval[[]entry](t, ctx, `[...document.querySelectorAll('#legend li')].map(li => {
			// Each part's content, which may run past the part's own box.
			const parts = [...li.children].filter(e => e.textContent !== '').map(e => { const r = document.createRange(); r.selectNodeContents(e); return r.getBoundingClientRect(); });
			const what = li.querySelector('.what');
			return { group: li.closest('.lg').querySelector('h4').textContent, text: li.textContent,
				overlap: Math.max(0, ...parts.slice(1).map((r, i) => parts[i].right - r.left)),
				words: what ? what.getBoundingClientRect().left : -1,
				past: what ? what.getBoundingClientRect().right - document.documentElement.clientWidth : 0 };
		})`)
		starts := map[string]float64{}
		seen := map[string]bool{}
		for _, e := range got {
			seen[e.Text[:min(len(e.Text), 12)]] = true
			if e.Overlap > 0 || e.Past > 0 {
				t.Errorf("at %dpx, the legend's entry %q runs %gpx into its next part and %gpx past the page; want neither", width, e.Text, e.Overlap, e.Past)
			}
			if e.Words < 0 {
				continue
			}
			if s, ok := starts[e.Group]; ok && s != e.Words {
				t.Errorf("at %dpx, the legend's entry %q starts its words at %g, and the first of %q at %g", width, e.Text, e.Words, e.Group, s)
			} else if !ok {
				starts[e.Group] = e.Words
			}
		}
		if !seen["go a line of"] || !seen["not compared"] {
			t.Fatalf("at %dpx, the legend explains neither a language's line nor not compared, which the test needs: %+v", width, got)
		}
	}
}

// TestProblemsWords: the header's buttons that open the problems
// hypercase found with the corpus each say how many there are, that they
// are problems with the corpus, and at which revision, by the name it was
// given, or its hash's first digits where that name is its hash. For the
// files on disk, a page of one revision names no revision, and a page of
// changes says on disk, apart from the base's. Each one's popover is
// headed as its button reads, and says what they are, as the to-do list of
// them does. Here an inputs file that doesn't map a file of its hypercase is a
// problem: one at the commit, and two on disk.
func TestProblemsWords(t *testing.T) {
	t.Parallel()
	g := toy(t)
	unmapped := func(archive string) {
		t.Helper()
		p := "step11/testdata/csv/" + archive + ".txtar"
		data := merged(t, g, p)
		wrote := strings.Replace(string(data), "-- out/import/go/inputs --\n", "-- out/import/go/error.txt --\nno such line\n-- out/import/go/inputs --\n", 1)
		if wrote == string(data) {
			t.Fatalf("%s has no inputs of import's hypercase to put error.txt before", p)
		}
		write(t, g, map[string]string{p: wrote})
	}
	unmapped("prices")
	commit := g.Commit("one problem")
	unmapped("loop")
	const what = "What hypercase found wrong with the corpus as it read it. The view shows what it can of each."
	// problemsJS is a script whose value is the header's problems buttons.
	const problemsJS = `[...document.querySelectorAll("#top button[data-pop^='[\"problems\"']")]`
	type button struct {
		Text  string `json:"text"`
		Title string `json:"title"`
	}
	atHEAD := button{"1 problem with the corpus at HEAD", what + "\nHEAD · one problem · " + commit[:12]}
	atHash := button{"1 problem with the corpus at " + commit[:12], what + "\none problem · " + commit[:12]}
	ctx := tab(t)
	for _, tt := range []struct {
		rev, base string
		want      []button
	}{
		{"", "", []button{{"2 problems with the corpus", what}}},
		{"HEAD", "", []button{atHEAD}},
		{"", "HEAD", []button{atHEAD, {"2 problems with the corpus on disk", what}}},
		{"", commit, []button{atHash, {"2 problems with the corpus on disk", what}}},
		{"HEAD", commit, []button{atHash, atHEAD}},
	} {
		page, m := viewOf(t, g, "step11", tt.rev, tt.base)
		if n := 2 - min(len(tt.rev), 1); len(m.Problems) != n {
			t.Fatalf("at %q with base %q, the model has problems %+v, and the test needs %d", tt.rev, tt.base, m.Problems, n)
		}
		do(t, ctx, load(page))
		got := eval[[]button](t, ctx, problemsJS+`.map(b => ({ text: b.textContent, title: b.title }))`)
		if !slices.Equal(got, tt.want) {
			t.Errorf("at %q with base %q, the header's problems buttons are %+v, want %+v", tt.rev, tt.base, got, tt.want)
			continue
		}
		for i, b := range got {
			pop := eval[[]string](t, ctx, fmt.Sprintf(`(() => {
				`+problemsJS+`[%d].click();
				const p = document.getElementById('pop');
				return [p.querySelector('h3').textContent, (p.querySelector('.note') || {}).textContent || ''];
			})()`, i))
			if want := []string{b.Text, what}; !slices.Equal(pop, want) {
				t.Errorf("at %q with base %q, the popover of %q reads %q, want %q", tt.rev, tt.base, b.Text, pop, want)
			}
		}
	}
	page, _ := serve(t, g, "")
	do(t, ctx, load(todo(page)), chromedp.Click(chromedp.CSS(`#tl-problems .twhy`)))
	if got, want := eval[[]string](t, ctx, `[document.querySelector('#tl-problems .tt').textContent, document.querySelector('#tl-problems .tw').textContent]`), []string{"problems with the corpus", what}; !slices.Equal(got, want) {
		t.Errorf("the to-do list of the problems reads %q, want %q", got, want)
	}
}

// TestFilesOnDiskWords: a page names the files on disk one way, the
// files on disk, wherever it names them: nothing a page of them shows or
// titles, in its matrix, in either of its modes, its legend, its popover
// of the problems or its to-do view, nor its title, calls them the working
// tree. Here the files on disk have an input HEAD doesn't, a changed
// output and a problem, so the page of the changes since HEAD says only
// the files on disk have the input, and names the problems on disk.
func TestFilesOnDiskWords(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const prices, loop = "step11/testdata/csv/prices.txtar", "step11/testdata/csv/loop.txtar"
	was := fmt.Sprintf("-- %s --\n4,6,10\n", calcStdout)
	data := string(merged(t, g, prices))
	changed := strings.Replace(data, was, fmt.Sprintf("-- %s --\n4,6,11\n", calcStdout), 1)
	ld := string(merged(t, g, loop))
	unmapped := strings.Replace(ld, "-- out/import/go/inputs --\n", "-- out/import/go/error.txt --\nno such line\n-- out/import/go/inputs --\n", 1)
	if changed == data || unmapped == ld {
		t.Fatalf("%s has no %q, or %s no inputs of import's hypercase, which the test changes", prices, was, loop)
	}
	write(t, g, map[string]string{prices: changed, "step11/testdata/csv/fresh.txtar": changed, loop: unmapped})
	// wordsJS is every word the page shows, every title and accessible
	// name in it, and its title.
	const wordsJS = `[document.title, document.body.innerText, ...[...document.querySelectorAll('[title]')].map(e => e.title), ...[...document.querySelectorAll('[aria-label]')].map(e => e.ariaLabel)].join('\n')`
	const problemsJS = `[...document.querySelectorAll("#top button[data-pop^='[\"problems\"']")].pop()`
	ctx := tab(t)
	for _, base := range []string{"", "HEAD"} {
		page, _ := viewOf(t, g, "step11", "", base)
		do(t, ctx, load(page))
		words := []string{eval[string](t, ctx, wordsJS)}
		if !eval[bool](t, ctx, `(b => !!b && (b.click(), true))(`+problemsJS+`)`) {
			t.Fatalf("with base %q, the header has no problems button", base)
		}
		words = append(words, eval[string](t, ctx, wordsJS))
		if base != "" {
			do(t, ctx, chromedp.Click(`#controls [data-set="show"][data-v="whole"]`))
			words = append(words, eval[string](t, ctx, wordsJS))
		}
		do(t, ctx, load(todo(page)))
		words = append(words, eval[string](t, ctx, wordsJS))
		all := strings.Join(words, "\n")
		seen := map[string]bool{}
		for _, line := range strings.Split(all, "\n") {
			if strings.Contains(line, "working tree") && !seen[line] {
				seen[line] = true
				t.Errorf("with base %q, the page reads %q, which names the working tree", base, line)
			}
		}
		want := []string{"hypercase view: the files on disk", "1 problem with the corpus"}
		if base != "" {
			want = []string{"hypercase view: HEAD to the files on disk", "1 problem with the corpus on disk", "only the files on disk have it", "the files on disk"}
		}
		for _, w := range want {
			if !strings.Contains(all, w) {
				t.Errorf("with base %q, the page doesn't read %q", base, w)
			}
		}
	}
}

// TestPerturbationRowOneLanguage: a perturbation only one language lists
// keeps a row of its variant, labelled with its language, on which only
// that language's tests run: a test with no lane in the language has no
// hypercase there, and says so, where its base case opens its variants. Where
// the perturbations of one name of two languages share a row, a test with
// no lane in either says it has no test in either. Here, first, only Rust
// lists looped, and withAudit gives Go audit alone; then zig, which
// withUnwritten gives, runs an audit of its own alone and lists no
// perturbation, beside Go's and Rust's looped. Each audit's base case of twice
// opens its variants, the base and a hand-written one.
func TestPerturbationRowOneLanguage(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	withoutPerturbations(t, g, lang.Go)
	withAudit(t, g, lang.Go)
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	// headers are the headers of the rows under twice's, as they read.
	headers := func() []string {
		return eval[[]string](t, ctx, `(() => { const out = []; for (let tr = `+x.rowJS(langsTwice, 1)+`; tr && !tr.querySelector('th.rh.lvl0'); tr = tr.nextElementSibling) out.push(tr.querySelector('th').textContent.trim().replace(/\s+/g, ' ')); return out; })()`)
	}
	entry := func(n int, test string) []string {
		return eval[[]string](t, ctx, `((td) => [td.textContent.trim().replace(/\s+/g, ' '), td.title])(`+x.entryJS(langsTwice, n, test)+`)`)
	}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsTwice}}))
	if got, want := headers(), []string{"base", "hand-written cycle circular", "perturbation looped/rust circular"}; !slices.Equal(got, want) {
		t.Fatalf("with Rust's looped alone, the rows under twice's are %q, want %q", got, want)
	}
	if got, want := entry(3, "audit"), []string{"no rust test", "twice · perturbation looped/rust × audit: only tests in rust run on a variant a perturbation in rust makes, and this test has none in rust"}; !slices.Equal(got, want) {
		t.Errorf("with Rust's looped alone, audit's entry of its row is %q, want %q", got, want)
	}

	h := langsToy(t)
	withUnwritten(t, h)
	rewriteToy(t, h, func(l string, r *registry.Registry) {
		if l != zig {
			return
		}
		for i := range r.Types {
			r.Types[i].Perturbations = nil
		}
		i := slices.IndexFunc(r.Suites, func(s registry.Suite) bool { return s.Name == "evaluate" })
		if i < 0 {
			t.Fatal("zig's registry lists no suite evaluate")
		}
		audit := r.Suites[i]
		audit.Name, audit.Description = "audit", "audit evaluates a sheet, as evaluate does, in zig alone."
		r.Suites = append(r.Suites, audit)
	}, func(string, *archive.Archive) {}, func(string) bool { return true })
	page, _ = serveAt(t, h, langsAt, "")
	x.load(withMatrix(page, map[string]any{"vo": []string{langsTwice}}))
	if got, want := headers(), []string{"base", "hand-written cycle circular", "perturbation looped = go rust circular"}; !slices.Equal(got, want) {
		t.Fatalf("with zig's audit, the rows under twice's are %q, want %q", got, want)
	}
	if got, want := entry(3, "audit"), []string{"no go or rust test", "twice · perturbation looped × audit: only tests in a perturbation’s language run on the variant it makes, and this test has none in go or rust"}; !slices.Equal(got, want) {
		t.Errorf("with zig's audit, audit's entry of looped's row is %q, want %q", got, want)
	}
}

// TestPerturbationRowDeclinedInOne: where one language's perturbation of a
// name declines an input and another's makes a variant of it, their row
// shows each language's line, its hypercase or its decline: the header names
// each language, the one that made a variant opening its input, and the
// one that declined titled with why, and the row isn't muted. Here Go's
// looped declines prices, and Rust's makes its variant.
func TestPerturbationRowDeclinedInOne(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rewriteToy(t, g, func(string, *registry.Registry) {}, func(p string, a *archive.Archive) {
		if p != langsPrices {
			return
		}
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
			m, err := archive.ParseMember(sec.Name)
			if err != nil {
				t.Fatal(err)
			}
			return m.Input().Kind() == archive.Perturbation && m.Input().Lang() == lang.Go
		})
		a.Sections = append(a.Sections, archive.Section{Name: archive.PerturbationID("looped", lang.Go).Section(archive.Declined).String(), Data: []byte("the sheet has no formula to loop\n")})
	}, func(line string) bool { return !strings.HasPrefix(line, "sheet/prices/perturbation/looped/go") })
	page, _ := serveAt(t, g, langsAt, "")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}}))
	if got, want := eval[[]string](t, ctx, `((th) => [th.className, th.textContent.trim().replace(/\s+/g, ' '), ...[...th.querySelectorAll(':scope > button.fwact, :scope > .fw.lang')].map(e => e.tagName + ' ' + e.textContent + ': ' + (e.dataset.open ? JSON.parse(e.dataset.open)[1] : e.title)), th.querySelector('.vp').title])(`+x.rowJS(langsPrices, 2)+`.querySelector('th'))`),
		[]string{"rh lvl1", "perturbation looped ≠ go rust circular", "SPAN go: perturbation looped/go: it declined the base", "BUTTON rust: sheet/prices/perturbation/looped/rust",
			"a perturbation of one name makes the same variant in every language: looped/go and looped/rust differ in declined, in/sheet/table.txt"}; !slices.Equal(got, want) {
		t.Errorf("the header of looped's row is %q, want %q", got, want)
	}
	if got, want := x.sides(langsPrices, 2, "evaluate"), []string{"go declined the sheet has no formula to loop", "rust passed="}; !slices.Equal(got, want) {
		t.Errorf("evaluate's entry of looped's row has the lines %q, want %q", got, want)
	}
}

// TestPerturbationRowPaths: a row of a perturbation's variants of more
// than one language has its paths' rows under it, where the path axis is
// open, each entry of which shows each language's hypercase of its own
// variant, as the row does. A gap on one language's hypercase of its variant
// leaves that line out of the built-in cross-check, in the row and in its
// paths' rows. The modal's compass steps from a language's hypercase in the
// row to the next test's, the other language's hypercase of its own variant.
// Here rustLoopWorded makes evaluate's languages differ on looped's
// variants, the model gives evaluate, in each language, a second path from
// the sheet corpus, direct, and a gap marks Go's evaluate-iterative hypercase
// of Go's looped variant of prices.
func TestPerturbationRowPaths(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	rustLoopWorded(t, g)
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(langsPrices)))
	if err != nil {
		t.Fatal(err)
	}
	a := archive.Parse(data)
	a.Sections = append(a.Sections, archive.Section{Name: archive.Gaps, Data: []byte("perturbation/looped/go " + goTest("evaluate-iterative") + " Go's evaluate-iterative is wrong on looped. Waits on sheets#3.\n")})
	g.Write(map[string]string{langsPrices: string(a.Place().Format())})
	_, m := serveAt(t, g, langsAt, "")
	for i := range m.Tests {
		if c := &m.Tests[i]; c.ID.Name() == "evaluate" {
			c.Paths = append([]view.Path{{Corpus: "sheet", Morphisms: []string{}}}, c.Paths...)
		}
	}
	m.Matrix = view.NewMatrix(m)
	page := servePage(t, m)
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"vo": []string{langsPrices}, "po": []string{langsPrices}}))
	var rows []string
	for n := 1; n <= 6; n++ {
		rows = append(rows, eval[string](t, ctx, `(`+x.rowJS(langsPrices, n)+`).querySelector('th').textContent.trim().replace(/\s+/g, ' ')`))
	}
	if want := []string{"base", "path 1 of 2", "path 2 of 2", "perturbation looped = go rust circular", "path 1 of 2", "path 2 of 2"}; !slices.Equal(rows, want) {
		t.Fatalf("the rows under prices's are %q, want %q", rows, want)
	}
	// evaluate-iterative takes the path via parse alone, and the gap
	// leaves the built-in cross-check one hypercase of it to compare.
	for n, want := range map[int]string{
		4: "parse: evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]",
		5: "evaluate:[go:= rust:=]≠ evaluate-iterative:",
		6: "evaluate:[go:= rust:=]≠ evaluate-iterative:[go:= rust:=]",
	} {
		if got := x.signs(langsPrices, n); got != want {
			t.Errorf("prices's row %d has the signs %q, want %q", n, got, want)
		}
	}
	if got, want := x.sides(langsPrices, 6, "evaluate-iterative"), []string{"go passed not compared=", "rust passed="}; !slices.Equal(got, want) {
		t.Errorf("evaluate-iterative's entry of looped's path via parse has the lines %q, want %q", got, want)
	}
	const loopedGo, loopedRust = "sheet/prices/perturbation/looped/go", "sheet/prices/perturbation/looped/rust"
	x.load(link(page, loopedGo+"#"+goTest("evaluate"), "", ""))
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#hypercase .compass .go')].map(b => b.dataset.go || 'none')`),
		[]string{"sheet/prices#" + goTest("evaluate"), loopedRust + "#" + rustTest("parse"), loopedRust + "#" + rustTest("evaluate"), "sheet/twice#" + goTest("evaluate")}; !slices.Equal(got, want) {
		t.Errorf("the compass of evaluate/go's hypercase of looped/go opens %q, up, before, after and below, want %q", got, want)
	}
}

// TestRowPartsOrder: the parts of a row of an input's variants, each a
// language's variant at the head or only at the base, are in a total
// order: the page's comparator gives a part against itself 0, and two
// parts opposite signs each way round, so their order depends on no
// engine. The test watches every sort of an array of parts the page
// does, as the page draws a perturbation's row in which the head has Go's
// variant and only the base Rust's.
func TestRowPartsOrder(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("both languages' looped")
	h := langsToy(t)
	withoutPerturbations(t, h, rust)
	becomes(t, g, h)
	page, _ := serveAt(t, g, langsAt, "HEAD")
	ctx := tab(t)
	if _, err := chromedp.Call(ctx, cdppage.AddScriptToEvaluateOnNewDocument, cdppage.AddScriptToEvaluateOnNewDocumentParams{Source: `(() => {
			const sort = Array.prototype.sort, name = p => (p.lang || 'no language') + (p.gone ? ', only before' : '');
			window.partSorts = { parts: 0, gone: 0, wrong: [] };
			Array.prototype.sort = function (f) {
				if (f && this.length && this.every(p => p && typeof p === 'object' && 'lang' in p && ('v' in p || 'gone' in p))) {
					for (const a of this) {
						window.partSorts.parts++;
						if (a.gone) window.partSorts.gone++;
						if (f(a, a) !== 0) window.partSorts.wrong.push(name(a) + ' against itself gives ' + f(a, a));
						for (const b of this) if (a !== b && Math.sign(f(a, b)) !== -Math.sign(f(b, a))) window.partSorts.wrong.push(name(a) + ' against ' + name(b) + ' gives ' + f(a, b) + ', and the other way round ' + f(b, a));
					}
				}
				return sort.call(this, f);
			};
		})()`}); err != nil {
		t.Fatal(err)
	}
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"ui": true, "vo": []string{langsPrices}}))
	type sorts struct {
		Parts int      `json:"parts"`
		Gone  int      `json:"gone"`
		Wrong []string `json:"wrong"`
	}
	got := eval[sorts](t, ctx, `window.partSorts`)
	if got.Parts == 0 || got.Gone == 0 {
		t.Fatalf("the page sorted %d parts of rows, %d only the base has; the test needs both", got.Parts, got.Gone)
	}
	if len(got.Wrong) > 0 {
		t.Errorf("the page orders a row's parts by a comparator that isn't total: %q", slices.Compact(slices.Sorted(slices.Values(got.Wrong))))
	}
}

// TestPerturbationRowNeighboursSince: given a base, a row of a
// perturbation's variants is placed by its first variant that changed, one
// only the base has included, and the modal's compass steps through the
// rows in the order the page draws them. Here the head takes Rust's looped
// out, and changes what evaluate/go wrote of prices and of its Go
// variant: Rust's variant disappeared, the most significant change, so
// looped's row is above prices's own.
func TestPerturbationRowNeighboursSince(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("both languages' looped")
	h := langsToy(t)
	withoutPerturbations(t, h, rust)
	rewrite(t, h, langsPrices, map[string]string{
		"out/evaluate/go/table.txt":                        "  |    A    |    B    |\n--+---------+---------+\n1 | 4       | 6       |\n2 | 11      |         |\n",
		"perturbation/looped/go/out/evaluate/go/error.txt": "A1 -> A1: a cycle\n",
	})
	becomes(t, g, h)
	page, m := serveAt(t, g, langsAt, "HEAD")
	const prices, loopedGo, loopedRust = "sheet/prices", "sheet/prices/perturbation/looped/go", "sheet/prices/perturbation/looped/rust"
	var variants []string
	for _, ro := range m.Changes.Rows {
		for _, io := range ro.Inputs {
			if strings.HasSuffix(langsPrices, io.Archive) {
				variants = io.Variants
			}
		}
	}
	if want := []string{loopedRust, prices, loopedGo}; !slices.Equal(variants, want) {
		t.Fatalf("prices's variants that changed are %q; the test needs %q", variants, want)
	}
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"ui": true, "vo": []string{langsPrices}}))
	var rows []string
	for n := 1; n <= 2; n++ {
		rows = append(rows, eval[string](t, ctx, `(`+x.rowJS(langsPrices, n)+`).querySelector('th').textContent.trim().replace(/\s+/g, ' ')`))
	}
	if want := []string{"perturbation looped go rust circular", "base"}; !slices.Equal(rows, want) {
		t.Fatalf("the rows under prices's are %q, want %q", rows, want)
	}
	const compass = `[...document.querySelectorAll('#hypercase .compass .go')].map(b => b.dataset.go || 'none')`
	evaluate := goTest("evaluate")
	for _, tt := range []struct {
		from string
		want []string
	}{
		{loopedGo, []string{"none", "none", "none", prices + "#" + evaluate}},
		{prices, []string{loopedGo + "#" + evaluate, "none", "none", "none"}},
	} {
		x.load(link(page, tt.from+"#"+evaluate, "", ""))
		if got := eval[[]string](t, ctx, compass); !slices.Equal(got, tt.want) {
			t.Errorf("the compass of %s#%s opens %q, up, before, after and below, want %q", tt.from, evaluate, got, tt.want)
		}
	}
}

// TestVariantFoldCounts: given a base, the fold of an input's rows of
// variants with no change counts the variants it folds, so it and the rows
// above it add up to the variants the input's handle counts, and its
// handle's title says it folds rows. Here only what evaluate/go wrote of
// twice's base changes, so twice's fold has cycle's row and looped's, with
// its variants of both languages: three variants in two rows.
func TestVariantFoldCounts(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("the toy")
	h := langsToy(t)
	rewrite(t, h, langsTwice, map[string]string{
		"out/evaluate/go/table.txt": "  |    A    |    B    |\n--+---------+---------+\n1 | 7       | 3       |\n2 |         |         |\n",
	})
	becomes(t, g, h)
	page, _ := serveAt(t, g, langsAt, "HEAD")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"ui": true, "vo": []string{langsTwice}}))
	text := func(n int) string {
		return eval[string](t, ctx, `(`+x.rowJS(langsTwice, n)+`).querySelector('th').textContent.trim().replace(/\s+/g, ' ')`)
	}
	if got, want := []string{text(0), text(1), text(2)}, []string{"twice▾ 4 variants", "base", "▸ 3 variants unchanged"}; !slices.Equal(got, want) {
		t.Errorf("twice's rows read %q, want %q", got, want)
	}
	if got, want := eval[string](t, ctx, `(`+x.rowJS(langsTwice, 2)+`).querySelector('th button[data-fold]').title`), "show the rows of variants with no change"; got != want {
		t.Errorf("twice's fold's handle is titled %q, want %q", got, want)
	}
}

// TestPerturbationRowSince: given a base, a perturbation whose variant only
// the base has in one language, and both revisions in another, has one
// row, whose header shades the language only the base has, and whose
// entries show the head's hypercase in the one language and the base's change
// in the other. The input's fold of its rows of variants with no change
// counts their variants: here the base. Here the head takes Rust's looped
// out.
func TestPerturbationRowSince(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("both languages' looped")
	h := langsToy(t)
	withoutPerturbations(t, h, rust)
	becomes(t, g, h)
	page, _ := serveAt(t, g, langsAt, "HEAD")
	ctx := tab(t)
	x := grid{t, ctx}
	x.load(withMatrix(page, map[string]any{"ui": true, "vo": []string{langsPrices}}))
	var rows []string
	for n := 1; n <= 2; n++ {
		rows = append(rows, eval[string](t, ctx, `(`+x.rowJS(langsPrices, n)+`).querySelector('th').textContent.trim().replace(/\s+/g, ' ')`))
	}
	if want := []string{"perturbation looped go rust circular", "▸ 1 variant unchanged"}; !slices.Equal(rows, want) {
		t.Fatalf("the rows under prices's are %q, want %q", rows, want)
	}
	// The title of the language only the base has names the base's commit,
	// whose hash differs from run to run.
	if got, want := eval[[]string](t, ctx, `[...`+x.rowJS(langsPrices, 1)+`.querySelectorAll('th > button.fwact, th > .fw.lang')].map(e => e.tagName + ' ' + e.textContent + ' ' + e.className + ': ' + e.title.split(' · ')[0])`),
		[]string{"BUTTON go fwact: perturbation looped/go: its input", "SPAN rust fw lang dl-del: perturbation looped/rust: only HEAD"}; !slices.Equal(got, want) {
		t.Errorf("the header of looped's row names %q, want %q", got, want)
	}
	if got, want := x.sides(langsPrices, 1, "evaluate"), []string{"go passed=", "rust − passed"}; !slices.Equal(got, want) {
		t.Errorf("evaluate's entry of looped's row has the lines %q, want %q", got, want)
	}
	// Each of the four inputs that had Rust's looped has Go's at the head,
	// so has looped's row there, and none has it only at the base.
	x.load(withMatrix(page, map[string]any{"mode": "align"}))
	options := eval[[]string](t, ctx, `[...document.querySelectorAll('select[data-f="align"] option')].map(o => o.textContent)`)
	if !slices.Contains(options, "perturbation looped (4)") {
		t.Errorf("the align control offers %q, want perturbation looped (4), with no input that has its row only before", options)
	}
}

// viewOf builds the view of the corpus root at dir in g, of the revision
// rev, or of the working tree where rev is "", given a base or not, and
// serves its page, as serveAt does.
func viewOf(t *testing.T, g *gittest.Repo, dir, rev, base string) (string, *view.Model) {
	t.Helper()
	m, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(g.Dir, filepath.FromSlash(dir)), Env: gittest.Env(), Rev: rev, Base: base})
	if err != nil {
		t.Fatal(err)
	}
	return servePage(t, m), m
}

// markJS is a script whose value says what the page's header has before
// what the page's script writes there: the mark's label, its width and
// height, and the id of what follows it.
const markJS = `(() => {
	const h = document.querySelector('body > header'), s = h && h.firstElementChild;
	if (!s || s.tagName !== 'svg') return h ? 'no mark: ' + h.innerHTML.slice(0, 80) : 'no header';
	const r = s.getBoundingClientRect();
	return [s.getAttribute('aria-label'), r.width, r.height, s.nextElementSibling ? s.nextElementSibling.id : ''].join(' ');
})()`

// topJS is a script whose value is what the page's script writes in the
// header: each element, by its tag and its classes, then its words.
const topJS = `[...document.querySelectorAll('#top > *')].map(e => [e.tagName.toLowerCase(), ...e.classList].join('.') + ' ' + e.textContent)`

// headerWordsJS is a script whose value is every word of the page's
// header, with each title in it.
const headerWordsJS = `(h => [h.textContent, ...[...h.querySelectorAll('[title]')].map(e => e.title)].join('\n'))(document.querySelector('body > header'))`

// tally returns what the header of one revision's page counts of a model:
// the base cases, every input against every test, a test of one name being one
// test whichever languages run it, and the hypercases, each language's result
// of a test on each of an input's variants, as the model's Cases count them in
// their hypercases. So a test can see that its toy
// tells those counts from others, it returns four more: reached, the
// inputs and tests of one name where the test reaches the input in some
// language; langs, every input against each language's test apart; once,
// the hypercases counted once whichever languages have them, the most
// any language has of an input and a test; and unreached, the inputs and
// tests the model says the test doesn't reach in any language.
func tally(m *view.Model) (baseCases, hypercases, reached, langs, once, unreached int) {
	key := map[string]string{}
	tests, langTests := 0, 0
	for _, tg := range m.Matrix.TestGroups {
		tests += len(tg.Tests)
		for _, mt := range tg.Tests {
			langTests += len(mt.Langs)
			for _, l := range mt.Langs {
				key[l.Test] = tg.Type + "\x00" + mt.Name
			}
		}
	}
	inputs := 0
	for _, rg := range m.Matrix.Rows {
		inputs += len(rg.Inputs)
		for _, in := range rg.Inputs {
			reach, most := map[string]bool{}, map[string]int{}
			for _, h := range in.Cases {
				hypercases += h.Hypercases
				most[key[h.Test]] = max(most[key[h.Test]], h.Hypercases)
				if h.Unreached == "" {
					reach[key[h.Test]] = true
				}
			}
			reached += len(reach)
			unreached += len(most) - len(reach)
			for _, n := range most {
				once += n
			}
		}
	}
	return inputs * tests, hypercases, reached, inputs * langTests, once, unreached
}

// plural is n and a word, as the page counts things: one, or many.
func plural(n int, one string) string {
	if n == 1 {
		return "1 " + one
	}
	return fmt.Sprintf("%d %ss", n, one)
}

// TestHeaderOneRevision: the header of one revision's page is hypercase's
// mark, then the view, named in words, and how many base cases and hypercases
// it has, and nothing else but the problems with the corpus, where there
// are any. The files on disk read as the current state, and the header
// never names them; a revision given by a name reads as the state at that
// name, and one given by its hash as the state at the hash's first 12
// digits, the name titled with which revision it is. A base case is an
// input and a test, every input against every test, a test of one name
// counted once whichever languages run it, whether or not the test reaches
// the input. A base case has no result: its hypercases do, each the test in
// one language on one of the input's variants, the base included. The Go
// toy has inputs and tests where the test doesn't reach the input; the toy
// in both languages has tests both run.
func TestHeaderOneRevision(t *testing.T) {
	t.Parallel()
	ctx := tab(t)
	for _, tt := range []struct {
		name             string
		toy              func(*testing.T) *gittest.Repo
		at               string
		unreached, langs bool
	}{
		{"go", toy, "step11", true, false},
		{"go and rust", langsToy, langsAt, false, true},
	} {
		g := tt.toy(t)
		commit := g.Commit("the toy")
		for _, rev := range []struct{ rev, name, title string }{
			{"", "Current state", ""},
			{"HEAD", "State at HEAD", "HEAD · the toy · " + commit[:12]},
			{commit[:7], "State at " + commit[:12], "the toy · " + commit[:12]},
		} {
			page, m := viewOf(t, g, tt.at, rev.rev, "")
			baseCases, hc, reached, langs, once, unreached := tally(m)
			if baseCases == hc || hc == reached || tt.unreached && (unreached == 0 || baseCases == reached) || tt.langs && (langs == baseCases || once == hc) {
				t.Fatalf("%s at %q: the toy has %d base cases, %d hypercases, %d inputs and tests where the test reaches the input, and %d where it doesn't, %d inputs against each language's test apart, and %d hypercases counted once whichever languages have them, and the test needs it to tell them apart", tt.name, rev.rev, baseCases, hc, reached, unreached, langs, once)
			}
			do(t, ctx, load(page), chromedp.WaitReady(`#top h1`))
			if got, want := eval[string](t, ctx, markJS), "hypercase 28 28 top"; got != want {
				t.Errorf("%s at %q: the header starts with %q, want hypercase's mark, 28px square, then what the script writes", tt.name, rev.rev, got)
			}
			want := []string{"h1 " + rev.name, "span.stat " + plural(baseCases, "base case") + " · " + plural(hc, "hypercase")}
			if got := eval[[]string](t, ctx, topJS); !slices.Equal(got, want) {
				t.Errorf("%s at %q: the header has %q, want %q", tt.name, rev.rev, got, want)
			}
			if got := eval[string](t, ctx, `(document.querySelector('#top h1 code') || {}).title || ''`); got != rev.title {
				t.Errorf("%s at %q: the revision's name is titled %q, want %q", tt.name, rev.rev, got, rev.title)
			}
			if got := eval[string](t, ctx, headerWordsJS); strings.Contains(got, "working tree") {
				t.Errorf("%s at %q: the header reads %q, which names the working tree", tt.name, rev.rev, got)
			}
		}
	}
	g := toy(t)
	const p = "step11/testdata/csv/prices.txtar"
	data := merged(t, g, p)
	wrote := strings.Replace(string(data), "-- out/import/go/inputs --\n", "-- out/import/go/error.txt --\nno such line\n-- out/import/go/inputs --\n", 1)
	if wrote == string(data) {
		t.Fatalf("%s has no inputs of import's hypercase to put error.txt before", p)
	}
	write(t, g, map[string]string{p: wrote})
	page, m := serve(t, g, "")
	if len(m.Problems) != 1 {
		t.Fatalf("the working tree has problems %+v, and the test needs one", m.Problems)
	}
	baseCases, hc, _, _, _, _ := tally(m)
	do(t, ctx, load(page), chromedp.WaitReady(`#top h1`))
	want := []string{"h1 Current state", "span.stat " + plural(baseCases, "base case") + " · " + plural(hc, "hypercase"), "button.link 1 problem with the corpus"}
	if got := eval[[]string](t, ctx, topJS); !slices.Equal(got, want) {
		t.Errorf("with a problem, the header has %q, want %q", got, want)
	}
	if got := eval[string](t, ctx, headerWordsJS); strings.Contains(got, "working tree") {
		t.Errorf("with a problem, the header reads %q, which names the working tree", got)
	}
}

// TestHeaderChanges: the header of a page of the changes from one revision
// to another is hypercase's mark, then the changes, named in words: since
// the base, where the other is the files on disk, which the header never
// names, and else from the one to the other, each named as one revision's
// page names it and titled with which revision it is; then how many base cases
// have a change. It gives neither the corpus root nor the registry format, and
// calls neither revision before or after.
func TestHeaderChanges(t *testing.T) {
	t.Parallel()
	g := toy(t)
	first := g.Commit("the toy")
	const archive = "step11/testdata/csv/prices.txtar"
	set := func(from, to string) {
		t.Helper()
		data := string(merged(t, g, archive))
		was := fmt.Sprintf("-- %s --\n%s\n", calcStdout, from)
		if !strings.Contains(data, was) {
			t.Fatalf("%s has no %q, which the test changes", archive, was)
		}
		write(t, g, map[string]string{archive: strings.Replace(data, was, fmt.Sprintf("-- %s --\n%s\n", calcStdout, to), 1)})
	}
	set("4,6,10", "4,6,11")
	second := g.Commit("prices totals 11")
	set("4,6,11", "4,6,12")
	ctx := tab(t)
	for _, tt := range []struct {
		rev, base, name string
		titles          []string
	}{
		{"", "HEAD", "Changes since HEAD", []string{"HEAD · prices totals 11 · " + second[:12]}},
		{"HEAD", first, "Changes from " + first[:12] + " to HEAD", []string{"the toy · " + first[:12], "HEAD · prices totals 11 · " + second[:12]}},
	} {
		page, m := viewOf(t, g, "step11", tt.rev, tt.base)
		do(t, ctx, load(page), chromedp.WaitReady(`#top h1`))
		if got, want := eval[string](t, ctx, markJS), "hypercase 28 28 top"; got != want {
			t.Errorf("from %s to %q: the header starts with %q, want hypercase's mark, 28px square, then what the script writes", tt.base, tt.rev, got)
		}
		got := eval[[]string](t, ctx, topJS)
		if len(got) < 2 || got[0] != "h1 "+tt.name || !strings.HasPrefix(got[1], "span.stat 1 base case with a change") {
			t.Errorf("from %s to %q: the header has %q, want %q, then 1 base case with a change", tt.base, tt.rev, got, tt.name)
		}
		for _, e := range got[min(len(got), 1):] {
			if !strings.HasPrefix(e, "span.stat ") {
				t.Errorf("from %s to %q: the header has %q, past what changed", tt.base, tt.rev, e)
			}
		}
		if got := eval[[]string](t, ctx, `[...document.querySelectorAll('#top h1 code')].map(c => c.title)`); !slices.Equal(got, tt.titles) {
			t.Errorf("from %s to %q: the revisions' names are titled %q, want %q", tt.base, tt.rev, got, tt.titles)
		}
		text := eval[string](t, ctx, `document.getElementById('top').textContent`)
		if words := eval[string](t, ctx, headerWordsJS); strings.Contains(words, "working tree") {
			t.Errorf("from %s to %q: the header reads %q, which names the working tree", tt.base, tt.rev, words)
		}
		for _, not := range []string{"corpus root", m.Root, "registry format", "before", "after"} {
			if strings.Contains(text, not) {
				t.Errorf("from %s to %q: the header, %q, says %q", tt.base, tt.rev, text, not)
			}
		}
	}
}

// wordsJS is a script whose value is what is wrong with each of
// hypercase's own words the page shows, and the kinds of word it shows:
// an outcome's, by its class, a language's, a gap's, one a click acts on,
// and any other.
const wordsJS = `(() => {
	const bad = [], kinds = new Set();
	for (const e of document.querySelectorAll('.fw, button.fwact')) {
		if (!e.getClientRects().length) continue;
		const s = getComputedStyle(e), p = getComputedStyle(e.parentElement);
		const say = what => bad.push(what + ': ' + e.outerHTML.slice(0, 160));
		for (const side of ['Top', 'Right', 'Bottom', 'Left']) {
			if (s['border' + side + 'Style'] !== 'none' && s['border' + side + 'Width'] !== '0px') say('a border at its ' + side);
			if (s['padding' + side] !== '0px') say('padding at its ' + side);
		}
		if (s.backgroundColor !== 'rgba(0, 0, 0, 0)' && !['dl-add', 'dl-del', 'dl-chg'].some(c => e.classList.contains(c))) say('the background ' + s.backgroundColor);
		if (s.textTransform !== 'none') say('text-transform ' + s.textTransform);
		if (s.letterSpacing !== 'normal') say('letter-spacing ' + s.letterSpacing);
		for (const f of ['fontSize', 'fontWeight', 'fontFamily']) if (s[f] !== p[f]) say(f + ' ' + s[f] + ', where its parent has ' + p[f]);
		const st = [...e.classList].find(c => c.startsWith('s-'));
		if (st && !e.textContent.startsWith(st.slice(2))) say('the outcome ' + st.slice(2) + ' in other words');
		kinds.add(st || ['fwact', 'lang', 'gap'].find(c => e.classList.contains(c)) || 'fw');
	}
	return { bad, kinds: [...kinds].sort() };
})()`

// TestPageWords: the page calls where an input meets a test a base case,
// and the test in one language on one of the input's variants a hypercase:
// in the switch of what a click on a base case does, in the matrix's and
// the modal's names, in the to-do lists' headings and what each list means,
// and where no base case has a change. The changed hypercases the
// matrix doesn't show read alike in the header, in their popover and in
// their to-do list. Nothing it shows or titles calls the one a hypercase or a
// case, or the others cases, as it did. The Go toy has known gaps; with a change
// since HEAD, a change to approve; and with no change but two the report
// ranks, one of an input neither revision has and one under a test the
// input's corpus doesn't reach, nothing that changed in the matrix, which
// shows neither, though the whole matrix shows the second's input and
// test, unreached.
func TestPageWords(t *testing.T) {
	t.Parallel()
	// wordsJS is every word of the page's parts, a list's meaning among
	// them, with each title and accessible name.
	const wordsJS = `[...['#top', '#controls', '#todo', '#matrix', '#legend'].map(s => document.querySelector(s).textContent), ...[...document.querySelectorAll('[title]')].map(e => e.title), ...[...document.querySelectorAll('[aria-label]')].map(e => e.ariaLabel)].join('\n')`
	// listsJS opens what each to-do list means, then reads each list's
	// heading and meaning.
	const listsJS = `(() => {
		for (const k of [...document.querySelectorAll('#todo button.twhy')].map(b => b.dataset.tw)) document.querySelector('#todo button.twhy[data-tw="' + k + '"]').click();
		return [...document.querySelectorAll('#todo section')].map(s => [...s.querySelectorAll('h2.th .tt, p.tw')].map(e => e.textContent).join(': '));
	})()`
	var words []string
	lists := func(page string, want ...string) {
		t.Helper()
		ctx := tab(t)
		do(t, ctx, load(todo(page)))
		got := eval[[]string](t, ctx, listsJS)
		for _, w := range want {
			if !slices.Contains(got, w) {
				t.Errorf("the to-do lists read %q, want %q among them", got, w)
			}
		}
		words = append(words, eval[string](t, ctx, wordsJS))
	}

	g := toy(t)
	g.Commit("the toy")
	page, _ := serve(t, g, "")
	ctx := tab(t)
	do(t, ctx, load(page))
	type control struct {
		Label   string   `json:"label"`
		Buttons []string `json:"buttons"`
	}
	got := eval[control](t, ctx, `(() => {
		const bs = [...document.querySelectorAll('#controls button[data-set="click"]')];
		return { label: bs.length ? bs[0].closest('.ctl').firstElementChild.textContent : '', buttons: bs.map(b => b.textContent + ': ' + b.title) };
	})()`)
	if want := (control{"a click on a base case", []string{
		"expand: Opens or closes the input’s variants and paths, for every test, and the test’s variants, for every input.",
		"hypercases: As a pivot table does: headers expand, and a click on a base case lists its hypercases.",
	}}); !reflect.DeepEqual(got, want) {
		t.Errorf("the switch of what a click does reads %+v, want %+v", got, want)
	}
	if got, want := eval[[]string](t, ctx, `[...document.querySelectorAll('#controls button[data-set="view"]')].map(b => b.textContent + ': ' + b.title)`), []string{"matrix: every input against every test", "to do: what to do, a hypercase a line"}; !slices.Equal(got, want) {
		t.Errorf("the switch of the view reads %q, want %q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `['#matrix-pane', '#hypercase'].map(s => document.querySelector(s).ariaLabel)`), []string{"Base cases", "A hypercase"}; !slices.Equal(got, want) {
		t.Errorf("the matrix and the modal are named %q, want %q", got, want)
	}
	words = append(words, eval[string](t, ctx, wordsJS))
	lists(page, "known gaps: Each hypercase’s test fails, and a gap marks it, or a gap marks a perturbation’s variant itself, by the issue the gap names.")

	m, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(g.Dir, "step11"), Env: gittest.Env(), Base: "HEAD"})
	if err != nil {
		t.Fatal(err)
	}
	if len(m.Changes.Cases) != 0 {
		t.Fatalf("the toy changed in %d hypercases since HEAD, and the test needs none", len(m.Changes.Cases))
	}
	var in *view.Input
	var test string
	for gi := range m.Matrix.Rows {
		for ii := range m.Matrix.Rows[gi].Inputs {
			for _, h := range m.Matrix.Rows[gi].Inputs[ii].Cases {
				if in == nil && h.Unreached != "" {
					in, test = &m.Matrix.Rows[gi].Inputs[ii], h.Test
				}
			}
		}
	}
	if in == nil {
		t.Fatal("every test of the toy reaches every input, and the test needs one that doesn't")
	}
	id, err := archive.ParseTestID(test)
	if err != nil {
		t.Fatal(err)
	}
	files := []view.FileChange{{Path: "stdout.txt", How: "changed"}}
	m.Changes.Unplaced = []view.HypercaseChange{{Input: "sheet/ghost", Test: goTest("calc"), Rank: view.KindBytes, Files: files}, {Input: in.Variants[0].Input, Test: test, Rank: view.KindBytes, Files: files}}
	m.AddTodo()
	page = servePage(t, m)
	do(t, ctx, load(page))
	if got, want := eval[string](t, ctx, `(document.querySelector('#matrix p.hint') || {}).textContent || ''`), "No base case has a change from before to after. The inputs and the tests fold below; each fold opens."; got != want {
		t.Errorf("with no change in the matrix, its hint reads %q, want %q", got, want)
	}
	if got, want := eval[[]string](t, ctx, `(() => {
		const b = document.querySelector("#top button[data-pop='[\"unplaced\"]']");
		if (!b) return [];
		b.click();
		const h = document.querySelector('#pop h3 .fw');
		return [b.textContent, h ? h.textContent + ': ' + h.title : '', String(document.querySelectorAll('#pop li').length)];
	})()`), []string{"2 changed hypercases the matrix doesn’t show", "changed hypercases the matrix doesn’t show: what the report ranks as changed, of an input neither revision has, or under a test their corpus doesn’t reach", "2"}; !slices.Equal(got, want) {
		t.Errorf("the header's button of the changes the matrix doesn't show, its popover's heading, and how many it lists, read %q, want %q", got, want)
	}
	words = append(words, eval[string](t, ctx, wordsJS))
	do(t, ctx, chromedp.Click(`#controls [data-set="show"][data-v="whole"]`))
	if got, want := eval[[]any](t, ctx, fmt.Sprintf(`[
		document.querySelectorAll('#matrix td.c.changed').length,
		[...document.querySelectorAll('#matrix td.c.u')].some(td => (td.title.includes(%[1]q) || td.title.includes(%[2]q)) && td.title.includes(%[3]q)),
		[...document.querySelectorAll('#matrix th')].some(th => th.textContent.includes('ghost')),
	]`, in.Name, in.Address, id.Name())), []any{0.0, true, false}; !reflect.DeepEqual(got, want) {
		t.Errorf("the whole matrix has [changed entries, an unreached entry of %s × %s, a row of sheet/ghost] %v, want %v", in.Address, id.Name(), got, want)
	}
	lists(page, "changed hypercases the matrix doesn’t show: What the report ranks as changed, of an input neither revision has, or under a test their corpus doesn’t reach. None opens; each shows the files that changed.")

	const archive = "step11/testdata/csv/prices.txtar"
	data := merged(t, g, archive)
	was := fmt.Sprintf("-- %s --\n4,6,10\n", calcStdout)
	if !strings.Contains(string(data), was) {
		t.Fatalf("%s has no %q, which the test changes", archive, was)
	}
	write(t, g, map[string]string{archive: strings.Replace(string(data), was, fmt.Sprintf("-- %s --\n4,6,11\n", calcStdout), 1)})
	page, _ = serve(t, g, "HEAD")
	lists(page, "to approve: What changed since before. Each hypercase opens with the left pane on what its test received and the right on its output, to judge the one against the other.")

	all := strings.Join(words, "\n")
	for _, old := range []string{"a click on a hypercase", "a click on a case", "case changed", "lists its cases", "a case a line", "Each case", "No hypercase changed", "the number of cases", "no case under", "nearest cases", "in no hypercase", "in no case", "hypercase changed", "hypercases changed", "not in the matrix"} {
		if strings.Contains(all, old) {
			t.Errorf("the page reads %q, as it did", old)
		}
	}
}

// TestPlainWordsDrawn: each of hypercase's own words the page shows, of
// one revision and of a change, in the header, the controls, the matrix
// with every input's variants open, the legend, a test's popover, the hypercase
// modal and the to-do view, is plain text: no border, no padding, no
// background but a delta's shade, no capitals, no spacing of its letters,
// and the font of the words around it. An outcome's word says the outcome
// in words, whatever its color.
func TestPlainWordsDrawn(t *testing.T) {
	t.Parallel()
	g := langsToy(t)
	g.Commit("the toy")
	rewrite(t, g, langsPrices, map[string]string{
		"out/evaluate/go/table.txt": "  |    A    |    B    |\n--+---------+---------+\n1 | 4       | 6       |\n2 | 11      |         |\n",
	})
	ctx := tab(t)
	x := grid{t, ctx}
	type words struct {
		Bad   []string `json:"bad"`
		Kinds []string `json:"kinds"`
	}
	kinds := map[string]bool{}
	check := func(what string) {
		t.Helper()
		w := eval[words](t, ctx, wordsJS)
		for _, b := range w.Bad {
			t.Errorf("%s: a word has %s", what, b)
		}
		for _, k := range w.Kinds {
			kinds[k] = true
		}
	}
	for _, base := range []string{"", "HEAD"} {
		page, m := serveAt(t, g, langsAt, base)
		var archives []string
		for _, rg := range m.Matrix.Rows {
			for _, in := range rg.Inputs {
				archives = append(archives, in.Archive)
			}
		}
		x.load(withMatrix(page, map[string]any{"vo": archives, "ui": true, "ut": true}))
		check(fmt.Sprintf("with base %q, the matrix", base))
		eval[bool](t, ctx, `(`+headerJS("parse")+`.querySelector('button.name').click(), true)`)
		if !until(t, ctx, `document.getElementById('pop').matches(':popover-open')`) {
			t.Fatalf("with base %q, parse's popover doesn't open", base)
		}
		check(fmt.Sprintf("with base %q, parse's popover", base))
		x.load(link(page, "sheet/prices#"+goTest("evaluate"), "", ""))
		if !shown(t, ctx).Open {
			t.Fatalf("with base %q, the modal of prices's hypercase of evaluate/go doesn't open", base)
		}
		check(fmt.Sprintf("with base %q, the modal", base))
		do(t, ctx, load(todo(page)), chromedp.WaitReady(`#todo`))
		check(fmt.Sprintf("with base %q, the to-do view", base))
	}
	for _, k := range []string{"fw", "fwact", "lang", "s-passed"} {
		if !kinds[k] {
			t.Errorf("the page showed no word of the kind %s, and the test needs one: it showed %v", k, slices.Sorted(maps.Keys(kinds)))
		}
	}
}

// matrixJS is a script whose value is the matrix a tab shows, but for its
// folds: each row's header, then each entry's tests, its classes and its
// words, leaving out each row that folds others, and each entry of the
// fold of tests.
const matrixJS = `(() => {
	const names = [...document.querySelectorAll('#matrix th.test')].map(th => th.querySelector('button.name').textContent);
	const words = e => e.textContent.trim().replace(/\s+/g, ' ');
	return [...document.querySelectorAll('#matrix tbody tr')].filter(tr => !tr.querySelector(':scope > th.fold')).map(tr => {
		const th = tr.querySelector(':scope > th');
		return [th ? words(th) : '', ...[...tr.querySelectorAll(':scope > td.c:not(.fold)')].map(td => {
			const c = Number(td.dataset.rc.split(',')[1]);
			return names.slice(c, c + td.colSpan).join('+') + ' [' + td.className + '] ' + words(td);
		})].join(' | ');
	});
})()`

// foldsJS is a script whose value counts what the matrix folds by: the rows
// that fold inputs, those that fold an input's rows of variants, the fold
// of tests, and the handles that open or close a fold.
const foldsJS = `[document.querySelectorAll('#matrix th.rh.lvl0.fold').length, document.querySelectorAll('#matrix th.rh.lvl1.fold').length, document.querySelectorAll('#matrix th.cgroup.fold').length, document.querySelectorAll('#matrix [data-fold]').length]`

// TestChangesWhole: given a base, a switch shows the whole matrix: every
// input and every test either revision has, in the order the changes lay
// them out, with every fold open and no fold, and the changes still
// marked, each entry as the changes show it with every fold open. It shows
// so a test in Go alone, one in Rust alone and those in both, entries
// that show the languages apart, those that show them once, and those
// that stand under several tests; a corpus in Go alone, or in Rust alone;
// and an input only the base has. The header says the same in either.
// The switch shows the changes by default, the page's link keeps which it
// shows, and neither one revision's page nor the to-do view has it.
func TestChangesWhole(t *testing.T) {
	t.Parallel()
	const table = "  |    A    |    B    |\n--+---------+---------+\n1 | 4       | 6       |\n2 | 11      |         |\n"
	out := func(test, l string) string {
		return archive.InputID{}.Out(archive.NewTestID(test, l), "table.txt").String()
	}
	ctx := tab(t)
	x := grid{t, ctx}
	const loop = langsAt + "/testdata/sheet/loop.txtar"
	for _, tt := range []struct {
		name  string
		langs []string
		gone  bool // the head has no loop
	}{
		{"go and rust", []string{lang.Go, rust}, false},
		{"go", []string{lang.Go}, false},
		{"rust", []string{rust}, false},
		{"go, with an input only the base has", []string{lang.Go}, true},
	} {
		g := langsToy(t)
		switch {
		case len(tt.langs) == 2:
			withAudit(t, g, lang.Go)
			withAuditAs(t, g, rust, "inspect")
		case tt.langs[0] == lang.Go:
			withoutLang(t, g, rust)
		default:
			withoutLang(t, g, lang.Go)
		}
		g.Commit("the toy")
		// Go's evaluate of prices changes, and not Rust's; each language's
		// evaluate-iterative of twice changes alike; audit, which Go alone
		// runs, of prices changes; and inspect, which Rust alone runs, of
		// twice.
		prices, twice := map[string]string{out("evaluate", tt.langs[0]): table}, map[string]string{}
		for _, l := range tt.langs {
			twice[out("evaluate-iterative", l)] = table
		}
		if len(tt.langs) == 2 {
			prices[out("audit", lang.Go)] = table
			twice[out("inspect", rust)] = table
		}
		rewrite(t, g, langsPrices, prices)
		rewrite(t, g, langsTwice, twice)
		if tt.gone {
			if err := os.Remove(filepath.Join(g.Dir, filepath.FromSlash(loop))); err != nil {
				t.Fatal(err)
			}
		}
		page, m := serveAt(t, g, langsAt, "HEAD")
		var archives, names, gone, tests []string
		for _, ro := range m.Changes.Rows {
			for _, io := range ro.Inputs {
				archives = append(archives, io.Archive)
				names = append(names, strings.TrimSuffix(path.Base(io.Archive), ".txtar"))
				if io.Gone {
					gone = append(gone, io.Archive)
				}
			}
		}
		if want := map[bool][]string{true: {loop}}[tt.gone]; !slices.Equal(gone, want) {
			t.Fatalf("%s: the inputs only the base has are %q, and the test needs %q", tt.name, gone, want)
		}
		for _, tg := range m.Changes.TestGroups {
			for _, to := range tg.Tests {
				tests = append(tests, to.Name)
			}
		}
		x.load(withMatrix(page, map[string]any{"vo": archives}))
		// Without loop, every test changed, in loop's base cases, so no
		// test folds.
		testFolds := map[bool]int{false: 1, true: 0}[tt.gone]
		if got := eval[[]int](t, ctx, foldsJS); got[0] != 1 || got[1] == 0 || got[2] != testFolds {
			t.Fatalf("%s: the changes have %v rows that fold inputs, rows that fold variants and folds of tests, and the test needs one, some and %d", tt.name, got, testFolds)
		}
		top := eval[[]string](t, ctx, topJS)
		x.load(withMatrix(page, map[string]any{"vo": archives, "ui": true, "ut": true, "uv": archives}))
		open := eval[[]string](t, ctx, matrixJS)
		x.load(withMatrix(page, map[string]any{"vo": archives, "show": "whole"}))
		if got := eval[[]int](t, ctx, foldsJS); !slices.Equal(got, []int{0, 0, 0, 0}) {
			t.Errorf("%s: the whole matrix has %v rows that fold inputs, rows that fold variants, folds of tests and handles of folds, want none", tt.name, got)
		}
		if got := eval[[]string](t, ctx, matrixJS); !slices.Equal(got, open) {
			t.Errorf("%s: the whole matrix shows\n%s\nwant the changes with every fold open, but the folds\n%s", tt.name, strings.Join(got, "\n"), strings.Join(open, "\n"))
		}
		if got := eval[[]string](t, ctx, topJS); !slices.Equal(got, top) {
			t.Errorf("%s: with the whole matrix, the header has %q, want what it has with the changes, %q", tt.name, got, top)
		}
		if got := eval[[]string](t, ctx, `[...document.querySelectorAll('#matrix th.rh.lvl0:not(.fold):not(.grp)')].map(th => (th.querySelector('button.name') || th.querySelector('code')).textContent)`); !slices.Equal(got, names) {
			t.Errorf("%s: the whole matrix's inputs are %q, want every input, as the changes lay them out, %q", tt.name, got, names)
		}
		if got := x.tests(); !slices.Equal(got, tests) {
			t.Errorf("%s: the whole matrix's tests are %q, want every test, as the changes lay them out, %q", tt.name, got, tests)
		}
		// entry is the classes of an entry of the whole matrix, by its
		// row and test, how many tests it stands under, and how many
		// languages' lines it has.
		entry := func(archive string, n int, test string) string {
			return eval[string](t, ctx, `(() => {
				try {
					const td = `+x.entryJS(archive, n, test)+`;
					return td.className + ' ' + td.colSpan + ' ' + td.querySelectorAll('.side').length;
				} catch (e) {
					return 'none';
				}
			})()`)
		}
		changed := func(e string) bool { return strings.Contains(" "+e+" ", " changed ") }
		if e := entry(langsPrices, 0, "evaluate"); !changed(e) || strings.HasSuffix(e, " 0") != (len(tt.langs) == 1) {
			t.Errorf("%s: the whole matrix's entry of prices under evaluate is %q, want it marked changed, with a line of each language where there are two", tt.name, e)
		}
		if e := entry(langsTwice, 0, "evaluate-iterative"); !changed(e) || !strings.HasSuffix(e, " 0") {
			t.Errorf("%s: the whole matrix's entry of twice under evaluate-iterative is %q, want it marked changed, shown once", tt.name, e)
		}
		for _, archive := range archives {
			if archive == langsPrices || archive == langsTwice || slices.Contains(gone, archive) {
				continue
			}
			if e := entry(archive, 0, "parse"); changed(e) || e == "none" {
				t.Errorf("%s: the whole matrix's entry of %s under parse is %q, want it unmarked, with no change", tt.name, archive, e)
			}
		}
		if got := eval[int](t, ctx, `[...document.querySelectorAll('#matrix td.c')].filter(td => td.colSpan > 1).length`); got == 0 {
			t.Errorf("%s: no entry of the whole matrix stands under several tests, and the test needs one", tt.name)
		}
		if len(tt.langs) == 2 {
			if e := entry(langsPrices, 0, "audit"); !changed(e) {
				t.Errorf("%s: the whole matrix's entry of prices under audit, in Go alone, is %q, want it marked changed", tt.name, e)
			}
			if e := entry(langsTwice, 0, "inspect"); !changed(e) {
				t.Errorf("%s: the whole matrix's entry of twice under inspect, in Rust alone, is %q, want it marked changed", tt.name, e)
			}
		}
		if tt.name != "go and rust" {
			continue
		}
		show := func() []string {
			return eval[[]string](t, ctx, `[...document.querySelectorAll('#controls [data-set="show"]')].map(b => b.textContent + (b.classList.contains('on') ? ' on' : ''))`)
		}
		x.load(page)
		if got, want := show(), []string{"changes on", "whole matrix"}; !slices.Equal(got, want) {
			t.Errorf("the switch reads %q, want %q", got, want)
		}
		do(t, ctx, chromedp.Click(`#controls [data-set="show"][data-v="whole"]`))
		if got, want := show(), []string{"changes", "whole matrix on"}; !slices.Equal(got, want) {
			t.Errorf("after a click on whole matrix, the switch reads %q, want %q", got, want)
		}
		x.load(eval[string](t, ctx, `location.href`))
		if got, want := show(), []string{"changes", "whole matrix on"}; !slices.Equal(got, want) {
			t.Errorf("at the page's link, after a click on whole matrix, the switch reads %q, want %q", got, want)
		}
		if got := eval[[]int](t, ctx, foldsJS); !slices.Equal(got, []int{0, 0, 0, 0}) {
			t.Errorf("at the page's link, after a click on whole matrix, the matrix has %v rows that fold inputs, rows that fold variants, folds of tests and handles of folds, want none", got)
		}
		do(t, ctx, chromedp.Click(`#controls [data-set="show"][data-v="changes"]`))
		if got := eval[[]int](t, ctx, foldsJS); got[0] != 1 || got[2] != 1 {
			t.Errorf("after a click on changes, the matrix has %v rows that fold inputs, rows that fold variants, folds of tests and handles of folds, want a row that folds inputs and a fold of tests", got)
		}
		count := func() []int {
			return eval[[]int](t, ctx, `[document.querySelectorAll('#controls [data-set="show"]').length, document.querySelectorAll('#controls [data-set="view"]').length]`)
		}
		do(t, ctx, load(todo(page)), chromedp.WaitReady(`#todo`))
		if got, want := count(), []int{0, 2}; !slices.Equal(got, want) {
			t.Errorf("the to-do view has %d of the switch's buttons and %d of the view's, want %v", got[0], got[1], want)
		}
		one, _ := serveAt(t, g, langsAt, "")
		x.load(one)
		if got, want := count(), []int{0, 2}; !slices.Equal(got, want) {
			t.Errorf("one revision's page has %d of the switch's buttons and %d of the view's, want %v", got[0], got[1], want)
		}
	}
}
