package hypercase_test

import (
	"bytes"
	"fmt"
	"maps"
	"path"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// Step 7: variants and perturbations.

// edit rewrites an archive in the sandbox, and the members of its packed
// files in the harness directories, as a person's edit: fn changes the
// archive merged with those members, as mergedFrom merges them. The
// sections people write go back to the archive, and each update-written
// one to its member, in the harness directory it came from, or, for one
// fn adds, that of the package whose update writes it.
func (s *sandbox) edit(rel, why string, fn func(a *archive.Archive)) {
	s.t.Helper()
	a, from := s.mergedFrom(rel)
	before := map[string][]byte{}
	for _, sec := range a.Sections {
		if _, ok := from[sec.Name]; ok {
			before[sec.Name] = sec.Data
		}
	}
	fn(a)
	corpus, name := path.Base(path.Dir(rel)), strings.TrimSuffix(path.Base(rel), ".txtar")
	hand := &archive.Archive{Comment: a.Comment}
	after := map[string][]byte{}
	for _, sec := range a.Sections {
		if m, err := archive.ParseMember(sec.Name); err == nil && !m.HandWritten() {
			after[sec.Name] = sec.Data
			continue
		}
		hand.Sections = append(hand.Sections, sec)
	}
	fileOf := func(n string) string {
		m, _ := archive.ParseMember(n)
		h, ok := from[n]
		if !ok {
			h = s.ownerOf(corpus, m)
		}
		return path.Join(h.dir, subtree.PackedFile(corpus, name)) + "/" + m.HarnessPath()
	}
	if data := hand.Format(); !bytes.Equal(data, s.read(rel)) {
		s.write(rel, data, why)
	}
	for _, n := range slices.Sorted(maps.Keys(before)) {
		if _, ok := after[n]; !ok {
			s.remove(fileOf(n), why)
		}
	}
	for _, n := range slices.Sorted(maps.Keys(after)) {
		if old, ok := before[n]; !ok || !bytes.Equal(old, after[n]) {
			s.write(fileOf(n), after[n], why)
		}
	}
}

// restoreMerged puts an archive and the files of its directory in the harness
// directories back to what was, an archive merged with them as merged
// returns it, as a person's edit.
func (s *sandbox) restoreMerged(rel string, was *archive.Archive, why string) {
	s.t.Helper()
	s.edit(rel, why, func(a *archive.Archive) {
		a.Comment = slices.Clone(was.Comment)
		a.Sections = slices.Clone(was.Sections)
	})
}

// sameMerged checks an archive merged with the files of its directory in
// the harness directories is what it was.
func (s *sandbox) sameMerged(rel string, before *archive.Archive) {
	s.t.Helper()
	if got, want := s.merged(rel).Format(), before.Format(); !bytes.Equal(got, want) {
		s.t.Errorf("%s, with the files of its harness directories, changed (-before +after):\n%s", rel, diff.Lines(want, got))
	}
}

// harnessFile returns the location, from the sandbox's top, of the member
// of name, an update-written section of the archive at rel, in its packed
// file in the harness directory of the package whose update writes it, as
// ownerOf finds it, and as subtree.SplitMember splits it.
func (s *sandbox) harnessFile(rel, name string) string {
	s.t.Helper()
	m, err := archive.ParseMember(name)
	if err != nil {
		s.t.Fatal(err)
	}
	corpus, base := path.Base(path.Dir(rel)), strings.TrimSuffix(path.Base(rel), ".txtar")
	return path.Join(s.ownerOf(corpus, m).dir, subtree.PackedFile(corpus, base)) + "/" + m.HarnessPath()
}

// writeMerged writes an archive that data gives merged with the files of
// its directory in the harness directories, as a person's edit: the
// sections people write to the archive at rel, and each update-written
// one to its file, in the harness directory of the package whose update
// writes it, as harnessFile finds it.
func (s *sandbox) writeMerged(rel string, data []byte, why string) {
	s.t.Helper()
	a := archive.Parse(data)
	hand := &archive.Archive{Comment: a.Comment}
	var written []archive.Section
	for _, sec := range a.Sections {
		if m, err := archive.ParseMember(sec.Name); err == nil && !m.HandWritten() {
			written = append(written, sec)
			continue
		}
		hand.Sections = append(hand.Sections, sec)
	}
	s.write(rel, hand.Format(), why)
	for _, sec := range written {
		s.write(s.harnessFile(rel, sec.Name), sec.Data, why)
	}
}

// removeArchive removes an archive in the sandbox, and its packed file in
// every harness directory, as a person's edit that deletes an input and
// the files updates wrote for it.
func (s *sandbox) removeArchive(rel, why string) {
	s.t.Helper()
	s.remove(rel, why)
	corpus, name := path.Base(path.Dir(rel)), strings.TrimSuffix(path.Base(rel), ".txtar")
	for _, h := range s.harnessDirs() {
		if file := path.Join(h.dir, subtree.PackedFile(corpus, name)); s.exists(file) {
			s.remove(file, why)
		}
	}
}

// drop removes the sections whose names start with prefix.
func drop(prefix string) func(a *archive.Archive) {
	return func(a *archive.Archive) {
		var kept []archive.Section
		for _, sec := range a.Sections {
			if !strings.HasPrefix(sec.Name, prefix) {
				kept = append(kept, sec)
			}
		}
		a.Sections = kept
	}
}

// set sets a section, adding it at the end when the archive lacks it.
func set(name, data string) func(a *archive.Archive) {
	return func(a *archive.Archive) {
		for i := range a.Sections {
			if a.Sections[i].Name == name {
				a.Sections[i].Data = []byte(data)
				return
			}
		}
		a.Sections = append(a.Sections, archive.Section{Name: name, Data: []byte(data)})
	}
}

// insert adds a section before the first whose name starts with before.
func insert(name, data, before string) func(a *archive.Archive) {
	return func(a *archive.Archive) {
		for i := range a.Sections {
			if strings.HasPrefix(a.Sections[i].Name, before) {
				a.Sections = append(a.Sections[:i], append([]archive.Section{{Name: name, Data: []byte(data)}}, a.Sections[i:]...)...)
				return
			}
		}
		a.Sections = append(a.Sections, archive.Section{Name: name, Data: []byte(data)})
	}
}

// TestVariants: each hand-written variant is an input, laid over the base,
// whose hypercases run as subtests named for it, and whose outputs an update
// writes beside its hand-written sections.
func TestVariants(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "variants")
	u := s.update("variants")
	s.passes(u)
	s.contains(u,
		"--- PASS: TestCorpus/script/twice/echo",
		"--- PASS: TestCorpus/script/twice/variant/cycle/echo",
		"--- PASS: TestCorpus/script/twice/variant/blank/echo",
		"--- PASS: TestCorpus/script/twice/variant/more/echo")
	s.catInput(twice)
	s.hasSections(twice, map[string]string{
		"out/echo/go/values.txt":               "a1 six\n",
		"variant/cycle/out/echo/go/error.txt":  "A1 -> B1 -> A1: cycle\n",
		"variant/cycle/out/echo/go/values.txt": "a1 six\n",
		"variant/more/out/echo/go/b.txt":       "b1 three\n",
		"variant/more/out/echo/go/values.txt":  "a1 six\n",
		"variant/blank/out/echo/go/inputs":     "",
		"variant/blank/out/echo/go/outcome":    "passed\n",
	}, "variant/blank/out/")
	s.passes(s.normal("variants"))

	// -run picks a variant's hypercase by its name.
	r := s.normal("variants", "-test.run=TestCorpus/script/twice/variant/cycle/echo")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/script/twice/variant/cycle/echo")
	s.lacks(r, "TestCorpus/script/twice/echo", "variant/more")

	// A variant inherits none of the base's flaws: each input states
	// its own.
	s.edit(twice, "move cycle's flaws to the base", func(a *archive.Archive) {
		drop("variant/cycle/flaws")(a)
		insert("flaws", "circular\n", "out/")(a)
	})
	r = s.normal("variants")
	s.fails(r,
		"script/twice: A1 is twice B1, which echo prints in words.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      no error, and the input states one of circular, dangling\n    Fix the code or the test.",
		"script/twice/variant/cycle: The do/ tree errs, as on a cycle.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1 -> B1 -> A1: cycle\n    Fix the code or the test.")
	s.done()
}

// TestVariantGaps: a hand-written variant's gaps mark its own hypercases as
// known gaps, as the base's do.
func TestVariantGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "variants")
	s.passes(s.update("variants"))
	s.edit(twice, "mark more's hypercase, and change what it prints, which its test fails", func(a *archive.Archive) {
		insert("variant/more/gaps", "echo/go b1 is three, in digits. Waits on sheets#3.\n", "variant/more/out/")(a)
		set("variant/more/in/do/out/b.txt", "b1 3\n")(a)
		insert("variant/more/in/do/fail-on", "3\n", "variant/more/in/do/out/")(a)
	})
	r := s.normal("variants")
	s.fails(r, "script/twice/variant/more: The do/ tree gains a second output.\n    echo: Does what the input's do/ tree says.\n    variant/more/gaps, line 1, marks the hypercase: \"echo/go b1 is three, in digits. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/more/out/echo/b.txt differs (-committed +got):")
	s.lacks(r, "--- FAIL: TestCorpus/script/twice/echo")
	// An update leaves the known gap as it is.
	before := s.merged(twice)
	s.fails(s.update("variants"), "marks the hypercase: \"")
	s.sameMerged(twice, before)
	s.done()
}

// negativeShared is an archive whose base's known gap three of its
// hand-written variants keep, two of which a variant/* line marks: kept
// has a line of its own, moved fails otherwise, with a line of its own, and
// fixed passes.
const negativeShared = `A1 is a negative number, on which echo errs.
-- in/do/error --
A1: unexpected "-"
-- gaps --
echo/go A negative number is valid. Waits on sheets#3.
variant/* echo/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo errs on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
-- variant/summed/about --
C1 sums A1 and B1, and echo errs on A1 as on the base.
-- variant/summed/in/do/out/c.txt --
c1 is a1 plus b1
-- variant/kept/about --
B1 is a number too, and echo errs on A1 as on the base.
-- variant/kept/gaps --
echo/go A negative number beside another is valid. Waits on sheets#4.
-- variant/kept/in/do/out/b.txt --
b1 4
-- variant/moved/about --
The number is in B1, so echo errs on B1.
-- variant/moved/gaps --
echo/go A negative number in B1 is valid. Waits on sheets#3.
-- variant/moved/in/do/error --
B1: unexpected "-"
-- variant/fixed/about --
A1 is positive, so echo errs on nothing.
-- variant/fixed/delete --
do/error
-- variant/fixed/in/do/out/values.txt --
a1 3
`

// TestSharedGaps: a variant/* line of the base's gaps marks each
// hand-written variant's hypercase of its test whose failure is the base's,
// where the variant's own gaps don't mark it, as a known gap. A hypercase that
// passes, or fails otherwise, it doesn't mark. Removing it unmarks every
// hypercase it marked, and a line that marks no hypercase fails.
func TestSharedGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "variants")
	const negative = "testdata/script/negative.txtar"
	s.write(negative, []byte(negativeShared), "a base whose gap its variants share")
	s.passes(s.update("variants"))
	s.catInput(negative)
	failure := "an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n"
	s.hasSections(negative, map[string]string{
		"out/echo/go/failure":                 failure,
		"variant/doubled/out/echo/go/failure": failure,
		"variant/summed/out/echo/go/failure":  failure,
		"variant/kept/out/echo/go/failure":    failure,
		"variant/moved/out/echo/go/failure":   "an error, and the input states none of circular, dangling: B1: unexpected \"-\"\n",
	}, "variant/fixed/out/echo/go/failure")
	written := s.merged(negative)
	s.passes(s.normal("variants"))

	// A hypercase the line marks is a known gap.
	s.edit(negative, "edit what doubled's hypercase of echo records", set("variant/doubled/out/echo/go/b.txt", "b1 is three times a1\n"))
	want := "script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    gaps, line 2, marks the hypercase: \"variant/* echo/go A negative number is valid. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/doubled/out/echo/b.txt differs (-committed +got):"
	r := s.normal("variants")
	s.fails(r, want)
	s.lacks(r, "--- FAIL: TestCorpus/script/negative/echo", "--- FAIL: TestCorpus/script/negative/variant/summed/echo")
	before := s.merged(negative)
	s.fails(s.update("variants"), want)
	s.sameMerged(negative, before)
	s.restoreMerged(negative, written, "put it back")

	// A variant's own line outranks it, whatever the hypercase's failure.
	s.edit(negative, "edit what kept's hypercase of echo records", set("variant/kept/out/echo/go/b.txt", "b1 5\n"))
	s.fails(s.normal("variants"), "variant/kept/gaps, line 1, marks the hypercase: \"echo/go A negative number beside another is valid. Waits on sheets#4.\"")
	s.restoreMerged(negative, written, "put it back")

	// A hypercase that fails otherwise isn't marked, and fails as an unmarked
	// hypercase does, naming the line and the failure it marks.
	s.edit(negative, "summed errs otherwise", insert("variant/summed/in/do/error", "A1: bad number\n", "variant/summed/in/"))
	r = s.normal("variants")
	s.fails(r, "script/negative/variant/summed: C1 sums A1 and B1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1: bad number\n    gaps, line 2, marks the hypercase where it fails with the base's failure, which is:\n      an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n    Fix the code or the test, or give the variant a gap of its own.")
	s.lacks(r, "--- FAIL: TestCorpus/script/negative/variant/doubled/echo")
	before = s.merged(negative)
	s.fails(s.update("variants"), "Fix the code or the test, or give the variant a gap of its own.")
	s.sameMerged(negative, before)
	s.restoreMerged(negative, written, "put it back")

	// Removing the line unmarks every hypercase it marked.
	s.edit(negative, "remove the variant/* line", set("gaps", "echo/go A negative number is valid. Waits on sheets#3.\n"))
	r = s.normal("variants")
	s.fails(r, "--- FAIL: TestCorpus/script/negative/variant/doubled/echo", "--- FAIL: TestCorpus/script/negative/variant/summed/echo",
		"script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n    Fix the code or the test.")
	s.lacks(r, "--- FAIL: TestCorpus/script/negative/variant/kept/echo", "--- FAIL: TestCorpus/script/negative/variant/moved/echo")
	s.restoreMerged(negative, written, "put it back")

	// Where the base's hypercase passes, its own line is closed, and the
	// variant/* line marks no hypercase, which fails too.
	s.edit(negative, "the base states circular, so its hypercase passes", insert("flaws", "circular\n", "gaps"))
	r = s.normal("variants")
	s.fails(r, "gaps, line 1, marks the hypercase, and its test passes.\n    If the gap is closed, remove the line.",
		"script/negative: A1 is a negative number, on which echo errs.\n    gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/go has no failure.\n    If the gap is closed, remove the line.",
		"gaps, line 2, marks the hypercase where it fails with the base's failure, and the base's hypercase has none.")
	s.restoreMerged(negative, written, "put it back")

	// A line that marks no hypercase fails, in every run, updates included.
	s.edit(negative, "drop the variants the line marks", func(a *archive.Archive) {
		drop("variant/doubled/")(a)
		drop("variant/summed/")(a)
	})
	marksNone := "script/negative: A1 is a negative number, on which echo errs.\n    gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/go that the variant's own gaps don't mark fails with the base's failure.\n    If no variant shares the base's gap, remove the line."
	s.fails(s.normal("variants"), marksNone)
	s.fails(s.update("variants"), marksNone)
	// A run that leaves a hand-written variant's hypercase out doesn't judge it.
	s.passes(s.normal("variants", "-test.run=TestCorpus/script/negative/variant/kept/"))
	s.edit(negative, "remove the line", set("gaps", "echo/go A negative number is valid. Waits on sheets#3.\n"))
	s.passes(s.normal("variants"))
	s.restoreMerged(negative, written, "put it back")

	// -run can pick a marked hypercase alone: the base's committed failure
	// stands in for its run's.
	r = s.normal("variants", "-test.run=TestCorpus/script/negative/variant/doubled/echo")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/script/negative/variant/doubled/echo")
	s.lacks(r, "--- PASS: TestCorpus/script/negative/echo")

	// A base's hypercase that panics without failing has no failure for the
	// line to match, so the line marks none, and says why.
	const panics = "testdata/script/panics.txtar"
	s.write(panics, []byte(`A1 is a negative number, on which echo panics.
-- in/do/panic --
unexpected "-"
-- gaps --
echo/go A negative number is valid. Waits on sheets#3.
variant/* echo/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo panics on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
`), "a base whose hypercase panics, as its variant's does")
	panicsNone := "script/panics: A1 is a negative number, on which echo panics.\n    gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/go panicked without failing, and the line matches only a failure.\n    Give each variant that panics as the base does a gap of its own, and remove this one."
	s.fails(s.update("variants", "-test.run=TestCorpus/script/panics/"), panicsNone)
	r = s.normal("variants", "-test.run=TestCorpus/script/panics/")
	s.fails(r, panicsNone, "--- FAIL: TestCorpus/script/panics/variant/doubled/echo")
	s.lacks(r, "--- FAIL: TestCorpus/script/panics/echo")
	s.removeArchive(panics, "remove it")

	// A hypercase that fails with the base's failure and then panics isn't
	// marked: the panic is no part of the base's gap.
	s.edit(negative, "summed fails as the base does, then panics", seq(
		insert("variant/summed/in/do/errorf", failure, "variant/summed/in/"),
		insert("variant/summed/in/do/panic", "boom\n", "variant/summed/in/")))
	r = s.normal("variants", "-test.run=TestCorpus/script/negative/")
	s.fails(r, "--- FAIL: TestCorpus/script/negative/variant/summed/echo", "echo panicked: boom")
	s.lacks(r, "--- FAIL: TestCorpus/script/negative/variant/doubled/echo")
	s.restoreMerged(negative, written, "put it back")

	// Where the base and its one variant each fail and then panic, the
	// line marks no hypercase, and says the variant's hypercase panicked too.
	const boom = "testdata/script/boom.txtar"
	s.write(boom, []byte(`A1 is a negative number, on which echo fails, then panics.
-- in/do/errorf --
A1: unexpected "-"
-- in/do/panic --
boom
-- gaps --
echo/go A negative number is valid. Waits on sheets#3.
variant/* echo/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo fails, then panics, as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
`), "a base that fails, then panics, as its variant does")
	r = s.normal("variants", "-test.run=TestCorpus/script/boom/")
	s.fails(r, "script/boom: A1 is a negative number, on which echo fails, then panics.\n    gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: each hand-written variant's hypercase of echo/go that fails with the base's failure panicked too, and the line marks no hypercase that panicked.\n    Fix what panics, or give each such variant a gap of its own, and remove this one.")
	s.lacks(r, "no hand-written variant's hypercase of echo/go that the variant's own gaps don't mark fails")
	s.removeArchive(boom, "remove it")

	// A variant whose hypercase panics without failing didn't fail with the
	// base's failure, even where the base's has no text.
	const mute = "testdata/script/mute.txtar"
	s.write(mute, []byte(`A1 is a negative number, on which echo fails with no text.
-- in/do/fail --
-- gaps --
echo/go A negative number is valid. Waits on sheets#3.
variant/* echo/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo panics without failing.
-- variant/doubled/in/do/panic --
boom
-- variant/doubled/delete --
do/fail
`), "a base that fails with no text, and a variant that panics without failing")
	r = s.normal("variants", "-test.run=TestCorpus/script/mute/")
	s.fails(r, "gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/go that the variant's own gaps don't mark fails with the base's failure.")
	s.lacks(r, "panicked too")
	s.removeArchive(mute, "remove it")

	// The files of a test no registry has are stale entries of the
	// harness directory they are in, though lines of the gaps mark them:
	// a gap keeps no file that no update writes any longer, and each of
	// its lines names a test no registry has.
	s.edit(negative, "files and lines of a test no registry has", func(a *archive.Archive) {
		set("gaps", "echo/go A negative number is valid. Waits on sheets#3.\nvariant/* echo/go A negative number is valid. Waits on sheets#3.\nshout/go A negative number is valid. Waits on sheets#3.\nvariant/* shout/go A negative number is valid. Waits on sheets#3.\n")(a)
		insert("out/shout/go/failure", "shouted\n", "variant/doubled/about")(a)
		insert("variant/doubled/out/shout/go/failure", "shouted\n", "variant/summed/about")(a)
	})
	s.fails(s.normal("variants"),
		"testdata/script/negative.txtar: gaps, line 3, names shout/go, and no go registry has a test named shout over the corpus script.",
		"testdata/script/negative.txtar: gaps, line 4, names shout/go, and no go registry has a test named shout over the corpus script.",
		"testdata/hypercase/go/_top/script/negative.hypercase/out/shout/ is left by an update, and no update of the package writes it any longer: the package owns no test shout over testdata/script/.",
		"testdata/hypercase/go/_top/script/negative.hypercase/variant/doubled/out/shout/ is left by an update, and no update of the package writes it any longer: the package owns no test shout over testdata/script/.")
	s.passes(s.update("variants"))
	s.hasSections(negative, nil, "out/shout/", "variant/doubled/out/shout/")
	s.done()
}

// TestSharedGapsHandWritten: a variant/* line marks no hypercase of a
// perturbation's variant, even one whose test fails with the base's
// failure: a line of the base's that names the perturbation marks that.
func TestSharedGapsHandWritten(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	const negative = "testdata/script/negative.txtar"
	s.write(negative, []byte(`A1 is a negative number, on which echo errs, beside the values it prints.
-- in/do/error --
A1: unexpected "-"
-- in/do/out/values.txt --
partial
-- gaps --
echo/go A negative number is valid. Waits on sheets#3.
variant/* echo/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo errs on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
`), "a base whose gap a hand-written variant and upper's variant share")
	r := s.update("perturbations")
	s.fails(r, "script/negative/perturbation/upper/go: Uppercases every file under do/out/.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n")
	s.lacks(r, "--- FAIL: TestCorpus/script/negative/variant/doubled/echo", "--- FAIL: TestCorpus/script/negative/echo")
	s.edit(negative, "mark upper's hypercase by a line that names upper", set("gaps", "echo/go A negative number is valid. Waits on sheets#3.\nvariant/* echo/go A negative number is valid. Waits on sheets#3.\nperturbation/upper/go echo/go A negative number is valid. Waits on sheets#3.\n"))
	s.passes(s.update("perturbations"))
	s.passes(s.normal("perturbations"))
	s.hasSections(negative, map[string]string{
		"variant/doubled/out/echo/go/failure":       "an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n",
		"perturbation/upper/go/out/echo/go/failure": "an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n",
	})
	s.done()
}

// TestVariantRootCheck: the root-package check reads each variant's
// description, flaws and gaps. A variant's files that no update of the
// package writes, of a test it doesn't own or a perturbation its corpus
// type doesn't list, are stale entries of its harness directory.
func TestVariantRootCheck(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "variants")
	s.passes(s.update("variants"))
	s.edit(twice, "a variant with no about, states and lines nothing declares, and files no update writes", func(a *archive.Archive) {
		drop("variant/blank/about")(a)
		insert("variant/more/flaws", "loopy\n", "variant/more/out/")(a)
		insert("variant/more/gaps", "format/go b1 prints wrongly. Waits on sheets#3.\n", "variant/more/out/")(a)
		insert("gaps", "perturbation/nope/go echo/go Waits on sheets#4.\n", "out/")(a)
		set("variant/more/out/shout/go/values.txt", "B1 THREE\n")(a)
		set("perturbation/nope/go/in/do/out/values.txt", "nope\n")(a)
		set("perturbation/nope/go/out/echo/go/values.txt", "nope\n")(a)
	})
	r := s.normal("variants")
	s.fails(r,
		"testdata/script/twice.txtar: variant/blank/about: the variant has no description: its about section is missing or empty\nWrite each variant's description, in prose, in its about section.",
		"testdata/script/twice.txtar: variant/more/flaws states loopy, and no registry under the module-root corpus lists a flaw of that name.",
		"testdata/script/twice.txtar: variant/more/gaps, line 1, names format/go, and no go registry has a test named format over the corpus script.",
		"testdata/script/twice.txtar: gaps, line 1, names perturbation/nope/go, and no corpus type of testdata/script/ in a go registry lists a perturbation named nope.\nList the perturbation, or remove the line.",
		"testdata/hypercase/go/_top/script/twice.hypercase/variant/more/out/shout/ is left by an update, and no update of the package writes it any longer: the package owns no test shout over testdata/script/.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./... to delete it.",
		"testdata/hypercase/go/_top/script/twice.hypercase/perturbation/nope/ is left by an update, and no update of the package writes it any longer: the corpus type of testdata/script/ lists no perturbation nope.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./... to delete it.")
	s.done()
}

// TestVariantForm: a variant's problems of form stop the archive's hypercases,
// as the base's do, and an update writes nothing to it.
func TestVariantForm(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "variants")
	s.passes(s.update("variants"))
	s.edit(twice, "delete a path the base lacks, and split cycle's hand-written sections", func(a *archive.Archive) {
		set("variant/blank/delete", "do/out/values.txt\ndo/out/gone.txt\n")(a)
		insert("variant/cycle/gaps", "echo/go Waits on sheets#5.\n", "variant/more/about")(a)
	})
	before := s.merged(twice)
	s.fails(s.normal("variants"),
		"testdata/script/twice.txtar has problems of form, so no test runs on it, and no update writes its files:\n  variant/blank/delete, line 2: the base has no do/out/gone.txt to remove\n  variant/cycle/gaps: the section sits apart from variant/cycle's other hand-written sections; each input's hand-written sections sit together")
	s.contains(s.update("variants"), "testdata/script/twice.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them.")
	s.sameMerged(twice, before)
	s.done()
}

// TestVariantsShared: a variant's hypercases are each test's, in the package
// that owns the test.
func TestVariantsShared(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "variants")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.edit(twice, "give the variants shout/ trees", func(a *archive.Archive) {
		insert("variant/cycle/in/shout/out/values.txt", "A1 CYCLE\n", "variant/blank/about")(a)
	})
	s.passes(s.update("variants"))
	s.passes(s.run("b", "variants-b", true))
	s.hasSections(twice, map[string]string{"variant/cycle/out/shout/go/values.txt": "A1 CYCLE\n", "out/shout/go/inputs": "", "variant/more/out/shout/go/inputs": ""}, "out/shout/go/", "variant/more/out/shout/go/")
	s.passes(s.normal("variants"))
	s.passes(s.run("b", "variants-b", false))
	s.done()
}

// TestPerturbations: an update writes each perturbation's variant of each base
// it doesn't decline, and each test's hypercases on it; a normal run checks
// them like goldens. For each base a perturbation declines, the update writes
// why, in its declined section: the probe's reason as the probe gives it,
// or, for a base that states a flaw the perturbation neither gives nor
// keeps, that flaw.
func TestPerturbations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	u := s.update("perturbations")
	s.passes(u)
	s.contains(u,
		"--- PASS: TestCorpus/script/twice/perturbation/looped/go/echo",
		"--- PASS: TestCorpus/script/twice/perturbation/upper/go/echo",
		"--- PASS: TestCorpus/script/errs/perturbation/upper/go/echo",
		"--- SKIP: TestCorpus/script/errs/perturbation/looped/go",
		"script/errs/perturbation/looped/go: looped declines the base: the base's do/ tree already errs",
		"--- SKIP: TestCorpus/script/garbled/perturbation/looped/go",
		"script/garbled/perturbation/looped/go: looped declines the base: the base states malformed, which looped neither gives nor keeps",
		"script/garbled/perturbation/upper/go: upper declines the base: the base states malformed, which upper neither gives nor keeps")
	s.hasSections("testdata/script/errs.txtar", map[string]string{"perturbation/looped/go/declined": "the base's do/ tree already errs\n"}, "perturbation/looped/go/", "perturbation/upper/go/declined")
	s.hasSections("testdata/script/garbled.txtar", map[string]string{
		"perturbation/looped/go/declined": "the base states malformed, which looped neither gives nor keeps\n",
		"perturbation/upper/go/declined":  "the base states malformed, which upper neither gives nor keeps\n",
	}, "perturbation/")
	s.hasSections(twice, nil, "perturbation/looped/go/declined", "perturbation/upper/go/declined")
	for _, a := range []string{"twice", "errs", "garbled"} {
		s.catInput("testdata/script/" + a + ".txtar")
	}
	s.cat("testdata/hypercase/go/_top/registry.json")
	s.passes(s.normal("perturbations"))
	s.done()
}

// TestPerturbationInputs: the package that owns a perturbation judges its
// variants' inputs like goldens, and an update replaces them whole.
func TestPerturbationInputs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.passes(s.update("perturbations"))
	fresh := s.merged(twice)

	s.edit(twice, "edit upper's input by hand, and add one it doesn't make", func(a *archive.Archive) {
		set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n")(a)
		insert("perturbation/upper/go/in/do/out/z.txt", "Z\n", "perturbation/upper/go/out/")(a)
	})
	r := s.normal("perturbations")
	s.fails(r,
		"script/twice/perturbation/upper/go: Uppercases every file under do/out/.\n    upper's variant of the base differs from its committed inputs:\n    perturbation/upper/in/do/out/values.txt differs (-committed +made):",
		"perturbation/upper/in/do/out/z.txt is no longer made\n    If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.",
		// The hypercases read the committed inputs.
		"perturbation/upper/out/echo/values.txt differs (-golden +got):",
		"perturbation/upper/out/echo/z.txt has no golden.")
	s.passes(s.update("perturbations"))
	s.sameMerged(twice, fresh)

	s.edit(twice, "remove upper's inputs, and leave its outputs", drop("perturbation/upper/go/in/"))
	s.fails(s.normal("perturbations"), "script/twice/perturbation/upper/go: Uppercases every file under do/out/.\n    upper's variant of the base isn't written: its owner's harness directory has none of its inputs.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write them, and read them before committing.")
	s.passes(s.update("perturbations"))
	s.sameMerged(twice, fresh)
	s.done()
}

// TestPerturbationBaseEdited: a base edited by hand can leave a perturbation's
// committed inputs ones no update would write: a delete line naming a path
// the base no longer has, or a view equal to the base's. Those are inputs
// that differ from what the perturbation makes, which its owner judges and
// its update rewrites, never problems of form, which stop the archive and
// which no update repairs.
func TestPerturbationBaseEdited(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.passes(s.update("trim"))
	s.hasSections(twice, map[string]string{"perturbation/trim/go/delete": "do/out/values.txt\n"})
	s.edit(twice, "rename the base's values.txt, which trim's delete names, and its golden", func(a *archive.Archive) {
		for i := range a.Sections {
			switch a.Sections[i].Name {
			case "in/do/out/values.txt":
				a.Sections[i].Name = "in/do/out/v.txt"
			case "out/echo/go/values.txt":
				a.Sections[i].Name = "out/echo/go/v.txt"
			}
		}
	})
	r := s.normal("trim")
	s.fails(r, "script/twice/perturbation/trim/go: Removes do/out/values.txt, and adds do/out/k.txt.\n    trim's variant of the base differs from its committed inputs:\n    perturbation/trim/delete is no longer made")
	s.lacks(r, "problems of form")
	s.passes(s.update("trim"))
	s.hasSections(twice, map[string]string{"perturbation/trim/go/out/echo/go/v.txt": "a1 six\n"}, "perturbation/trim/go/delete")
	s.passes(s.normal("trim"))

	for _, a := range []string{twice, "testdata/script/errs.txtar", "testdata/script/garbled.txtar"} {
		s.edit(a, "drop trim's variant, which the next registrations don't list", drop("perturbation/trim/go/"))
	}
	s.passes(s.update("perturbations"))
	s.edit(twice, "give the base what looped adds, so looped's committed variant equals it", func(a *archive.Archive) {
		insert("in/do/error", "A1 -> A1: cycle\n", "in/do/out/")(a)
		insert("in/resolve/error", "A1 -> A1: cycle\n", "out/")(a)
		insert("flaws", "circular\n", "out/")(a)
	})
	r = s.normal("perturbations")
	s.fails(r, "perturbation/looped/in/do/error and perturbation/looped/in/resolve/error are written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to remove them.")
	s.lacks(r, "problems of form")
	s.fails(s.update("perturbations"), "perturbation/looped/out/echo/error.txt is recorded, and looped declines the base")
	s.hasSections(twice, nil, "perturbation/looped/go/in/")
	s.done()
}

// TestPerturbationInvalidInputs: a perturbation's committed inputs edited by
// hand into ones that make no input view are judged as inputs, never as
// problems of form: a normal run, in any package, would read them, so it
// fails the variant's hypercases, and the owner's update rewrites them. When
// the perturbation declines the base, no run reads them, and only the
// owner's fails, on their being there at all.
func TestPerturbationInvalidInputs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", true))
	fresh := s.merged(twice)
	const (
		failure = "script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    The committed inputs for looped's variant are invalid, and no test runs on them:\n      "
		repair  = "\n    The module's update, FIXTURE_UPDATE_GOLDEN=1 go test ./..., rewrites them, in the package that owns looped."
	)
	for _, e := range []struct {
		desc, section, data, before, problem string
	}{
		{"lay a file over looped's view below the base's values.txt", "perturbation/looped/go/in/do/out/values.txt/x", "x\n", "perturbation/looped/go/in/resolve/",
			"perturbation/looped/go: the variant's input view holds do/out/values.txt, and do/out/values.txt/x below it"},
		{"give looped a delete line that is no path", "perturbation/looped/go/delete", "../x\n", "perturbation/looped/go/out/",
			`perturbation/looped/delete, line 1: "../x" is not a path in the input view`},
		{"give looped a delete line twice", "perturbation/looped/go/delete", "do/out/values.txt\ndo/out/values.txt\n", "perturbation/looped/go/out/",
			"perturbation/looped/delete, line 2: do/out/values.txt is listed twice, on lines 1 and 2"},
		{"give looped an empty delete", "perturbation/looped/go/delete", "", "perturbation/looped/go/out/",
			"perturbation/looped/delete: the section is empty; a variant that removes nothing has no delete section"},
	} {
		s.edit(twice, e.desc, insert(e.section, e.data, e.before))
		r := s.normal("perturbations")
		s.fails(r, failure+e.problem+repair)
		s.lacks(r, "problems of form", "differs from its committed inputs", "If no package owns")
		s.fails(s.run("b", "tr-b", false), failure+e.problem+repair)
		// b's update reads what looped makes, and leaves the inputs to
		// looped's owner, whose update rewrites them.
		s.passes(s.run("b", "tr-b", true))
		s.passes(s.update("perturbations"))
		s.sameMerged(twice, fresh)
		s.passes(s.normal("perturbations"))
		s.passes(s.run("b", "tr-b", false))
	}

	// Inputs for a base the perturbation declines are read by no hypercase. The
	// owner's normal run fails on them, valid or not, and its update
	// removes them; another package's run passes the variant by.
	errs := "testdata/script/errs.txtar"
	before := s.merged(errs)
	s.edit(errs, "give looped, which declines errs, an empty delete", insert("perturbation/looped/go/delete", "", "perturbation/looped/go/declined"))
	r := s.normal("perturbations")
	s.fails(r, "script/errs/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/delete is written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to remove them.")
	s.lacks(r, "are invalid")
	b := s.run("b", "tr-b", false)
	s.passes(b)
	s.contains(b, "script/errs/perturbation/looped/go: looped declines the base: the base's do/ tree already errs")
	s.passes(s.update("perturbations"))
	s.sameMerged(errs, before)
	s.passes(s.normal("perturbations"))
	s.done()
}

// TestPerturbationDeclines: when a perturbation no longer applies to a base, its
// owner's update replaces the variant's inputs with its declined section,
// which says why, in one update, and what is left under
// perturbation/<name>/<lang>/out/ is each test's orphan. When it applies again,
// the update replaces the declined section with the variant's inputs.
func TestPerturbationDeclines(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.passes(s.update("perturbations"))
	fresh := s.merged(twice)
	s.edit(twice, "make the base err, so looped declines it", func(a *archive.Archive) {
		insert("in/do/error", "A1 -> B1 -> A1: cycle\n", "out/")(a)
		insert("flaws", "circular\n", "out/")(a)
	})
	erring := s.merged(twice)
	r := s.normal("perturbations")
	s.fails(r,
		"script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/in/do/error and perturbation/looped/in/resolve/error are written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to remove them.",
		"    perturbation/looped/declined has no golden, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read it before committing.",
		"perturbation/looped/out/echo/error.txt is recorded, and looped declines the base: the base's do/ tree already errs\n    If the perturbation should make the variant, fix it. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.")
	// The update replaces the inputs with the declined section, and fails
	// on the orphans.
	s.fails(s.update("perturbations"), "perturbation/looped/out/echo/error.txt is recorded, and looped declines the base")
	s.hasSections(twice, map[string]string{"perturbation/looped/go/declined": "the base's do/ tree already errs\n"}, "perturbation/looped/go/in/", "perturbation/looped/go/delete")
	r = s.normal("perturbations")
	s.lacks(r, "are written, and looped declines the base", "perturbation/looped/declined")
	s.edit(twice, "delete looped's outputs by hand", drop("perturbation/looped/go/out/"))
	s.passes(s.normal("perturbations"))
	declined := s.merged(twice)

	// A hand edit of the section fails a normal run, and so does its
	// removal, and the update writes it again.
	s.edit(twice, "edit looped's declined section by hand", set("perturbation/looped/go/declined", "the base errs\n"))
	s.fails(s.normal("perturbations"), "script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined differs (-golden +got):\n    - the base errs\n    + the base's do/ tree already errs\n    If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.")
	s.passes(s.update("perturbations"))
	s.sameMerged(twice, declined)
	s.edit(twice, "remove looped's declined section", drop("perturbation/looped/go/declined"))
	s.fails(s.normal("perturbations"), "script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined has no golden, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read it before committing.")
	s.passes(s.update("perturbations"))
	s.sameMerged(twice, declined)

	// When looped applies again, the update replaces the declined section
	// with the variant's inputs, and writes its hypercases. The base doesn't
	// err, and the archive records that looped declines it, as it did.
	s.restoreMerged(twice, fresh, "the base as it was, which looped doesn't decline")
	s.edit(twice, "record that looped declines the base, in place of its variant", func(a *archive.Archive) {
		drop("perturbation/looped/go/")(a)
		insert("perturbation/looped/go/declined", "the base's do/ tree already errs\n", "perturbation/upper/go/")(a)
	})
	s.fails(s.normal("perturbations"),
		"script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined is written, and looped doesn't decline the base: it makes its variant.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.",
		"    looped's variant of the base isn't written: its owner's harness directory has none of its inputs.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write them, and read them before committing.")
	s.passes(s.update("perturbations"))
	s.sameMerged(twice, fresh)
	s.passes(s.normal("perturbations"))

	// And the reverse, from the archive the update wrote, in one update:
	// the inputs go, and the declined section comes, beside the orphans.
	s.restoreMerged(twice, erring, "make the base err again")
	s.fails(s.update("perturbations"), "perturbation/looped/out/echo/error.txt is recorded, and looped declines the base")
	s.hasSections(twice, map[string]string{"perturbation/looped/go/declined": "the base's do/ tree already errs\n"}, "perturbation/looped/go/in/", "perturbation/looped/go/delete")
	s.done()
}

// TestPerturbationGaps: a known gap in a hypercase of a perturbation's variant is a
// line of the base's gaps that names the perturbation, and marks the hypercase,
// whose test fails on the variant and passes on the base.
func TestPerturbationGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	errs := "testdata/script/errs.txtar"
	s.edit(errs, "mark upper's hypercase of echo, whose test fails on what upper makes", func(a *archive.Archive) {
		insert("gaps", "perturbation/upper/go echo/go partial stays lowercase. Waits on sheets#7.\n", "out/")(a)
		insert("in/do/fail-on", "PARTIAL\n", "in/do/out/")(a)
	})
	s.passes(s.update("perturbations"))
	s.hasSections(errs, map[string]string{
		"perturbation/upper/go/out/echo/go/failure": "values.txt contains PARTIAL\n",
		"out/echo/go/values.txt":                    "partial\n",
	}, "out/echo/go/failure")
	s.passes(s.normal("perturbations"))

	// The known gap's files record today's behavior, so one edited by
	// hand fails it, and no other hypercase.
	s.edit(errs, "edit what upper's hypercase of echo records", set("perturbation/upper/go/out/echo/go/values.txt", "partial\n"))
	r := s.normal("perturbations")
	s.fails(r, "script/errs/perturbation/upper/go: Uppercases every file under do/out/.\n    echo: Does what the input's do/ tree says.\n    gaps, line 1, marks the hypercase: \"perturbation/upper/go echo/go partial stays lowercase. Waits on sheets#7.\"")
	s.lacks(r, "--- FAIL: TestCorpus/script/errs/echo")
	s.edit(errs, "put it back", set("perturbation/upper/go/out/echo/go/values.txt", "PARTIAL\n"))

	// A line that marks a hypercase of a variant its perturbation declines fails.
	s.edit("testdata/script/garbled.txtar", "mark looped's hypercase of echo", insert("gaps", "perturbation/looped/go echo/go Waits on sheets#8.\n", "out/"))
	s.fails(s.normal("perturbations"), "script/garbled/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    gaps, line 1, marks perturbation/looped/go echo/go, where no hypercase exists, since looped declines the base: the base states malformed, which looped neither gives nor keeps\n    Remove the line, or fix the perturbation.")
	s.done()
}

// TestPerturbationVariantGap: a line of the base's gaps that names a
// perturbation's variant, and then no test, marks the variant itself, whose
// committed sections record today's behavior. No update rewrites them, and
// every run's hypercases read them. The owner's runs, normal and update alike,
// fail where what the perturbation makes of the base differs from them, as
// a run fails where a known gap's hypercase changes: here upper's jenny doubles
// what it uppercases, and looped declines a base whose variant the archive
// commits, then makes the variant of a base the archive records it
// declining. A marked variant whose sections are gone is one the update
// writes, as it writes one no gap marks.
func TestPerturbationVariantGap(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.passes(s.update("perturbations"))
	s.edit(twice, "mark upper's variant", insert("gaps", "perturbation/upper/go * upper keeps the case of each letter. Waits on sheets#11.\n", "out/"))
	marked := s.merged(twice)
	s.passes(s.normal("perturbations"))
	s.passes(s.update("perturbations"))
	s.sameMerged(twice, marked)

	// upper's jenny now doubles what it uppercases. The update fails on the
	// change, and writes nothing to the variant; the normal run fails on it
	// too, and its hypercase reads the committed inputs.
	changed := "script/twice/perturbation/upper/go: Uppercases every file under do/out/.\n" +
		"gaps, line 1, marks the variant: \"perturbation/upper/go * upper keeps the case of each letter. Waits on sheets#11.\"\n" +
		"Its committed files record today's behavior, and upper now gives different ones:\n" +
		"perturbation/upper/in/do/out/values.txt differs (-committed +made):\n" +
		"  A1 SIX\n+ A1 SIX\n" +
		"If the gap is closed, remove the line. If the wrong behavior changed shape, delete the variant's in/, delete and declined files."
	s.fails(s.update("tr-jenny"), changed)
	s.sameMerged(twice, marked)
	r := s.normal("tr-jenny")
	s.fails(r, changed)
	s.contains(r, "--- PASS: TestCorpus/script/twice/perturbation/upper/go/echo")

	// A person deletes the variant's inputs, and the update writes them as
	// upper makes them now.
	s.edit(twice, "delete upper's variant's inputs", drop("perturbation/upper/go/in/"))
	s.passes(s.update("tr-jenny"))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/in/do/out/values.txt":   "A1 SIX\nA1 SIX\n",
		"perturbation/upper/go/out/echo/go/values.txt": "A1 SIX\nA1 SIX\n",
	})
	s.passes(s.normal("tr-jenny"))

	// A person gives the marked variant inputs that make no input view.
	// Every run fails on them, and no test runs on them; the update leaves
	// them, for a person to fix.
	s.edit(twice, "give upper an empty delete", insert("perturbation/upper/go/delete", "", "perturbation/upper/go/out/"))
	invalid := s.merged(twice)
	broken := "The committed inputs for upper's variant are invalid, and no test runs on them:\n" +
		"perturbation/upper/delete: the section is empty; a variant that removes nothing has no delete section\n" +
		"A gap marks the variant: fix them by hand."
	s.fails(s.update("tr-jenny"), broken)
	s.sameMerged(twice, invalid)
	r = s.normal("tr-jenny")
	s.fails(r, broken)
	s.lacks(r, "TestCorpus/script/twice/perturbation/upper/go/echo")
	s.edit(twice, "remove upper's empty delete", drop("perturbation/upper/go/delete"))
	s.passes(s.normal("tr-jenny"))

	// looped's variant, marked, and a base that errs, which looped
	// declines. The update fails on the change and leaves the variant's
	// inputs, which its hypercases read, in place of a declined section.
	s.restoreMerged(twice, marked, "upper's variant as upper made it")
	s.edit(twice, "mark looped's variant, and make the base err, so looped declines it", func(a *archive.Archive) {
		set("gaps", "perturbation/looped/go * looped makes a variant of a base that errs. Waits on sheets#12.\n")(a)
		insert("in/do/error", "A1 -> B1 -> A1: cycle\n", "out/")(a)
		insert("flaws", "circular\n", "out/")(a)
	})
	declines := "script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n" +
		"gaps, line 1, marks the variant: \"perturbation/looped/go * looped makes a variant of a base that errs. Waits on sheets#12.\"\n" +
		"Its committed files record today's behavior, and looped now gives different ones:\n" +
		"perturbation/looped/declined is new\n" +
		"perturbation/looped/in/do/error is no longer made\n" +
		"perturbation/looped/in/resolve/error is no longer made\n"
	s.fails(s.update("perturbations"), declines)
	s.hasSections(twice, map[string]string{"perturbation/looped/go/in/do/error": "A1 -> A1: cycle\n"}, "perturbation/looped/go/declined")
	r = s.normal("perturbations")
	s.fails(r, declines)
	s.contains(r, "--- PASS: TestCorpus/script/twice/perturbation/looped/go/echo")

	// Without the variant's sections, the update records that looped
	// declines the base, and leaves that in place after.
	s.edit(twice, "delete looped's variant's sections", drop("perturbation/looped/go/"))
	s.passes(s.update("perturbations"))
	s.hasSections(twice, map[string]string{"perturbation/looped/go/declined": "the base's do/ tree already errs\n"}, "perturbation/looped/go/in/")
	s.passes(s.normal("perturbations"))
	recorded := s.merged(twice)
	s.passes(s.update("perturbations"))
	s.sameMerged(twice, recorded)

	// The archive records that looped declines a base that doesn't err,
	// and a gap marks the variant: looped makes it. The update fails on the
	// change, and leaves the declined section in place; once the line is
	// gone, it writes the variant.
	s.restoreMerged(twice, marked, "upper's variant as upper made it, and a base that doesn't err")
	s.edit(twice, "mark looped's variant, and record that looped declines the base, in place of the variant", func(a *archive.Archive) {
		set("gaps", "perturbation/looped/go * looped makes a variant of a base that errs. Waits on sheets#12.\n")(a)
		drop("perturbation/looped/go/")(a)
		insert("perturbation/looped/go/declined", "the base's do/ tree already errs\n", "perturbation/upper/go/")(a)
	})
	makes := "script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n" +
		"gaps, line 1, marks the variant: \"perturbation/looped/go * looped makes a variant of a base that errs. Waits on sheets#12.\"\n" +
		"Its committed files record today's behavior, and looped now gives different ones:\n" +
		"perturbation/looped/in/do/error is new\n" +
		"perturbation/looped/in/resolve/error is new\n" +
		"perturbation/looped/declined is no longer made\n"
	s.fails(s.update("perturbations"), makes)
	s.hasSections(twice, map[string]string{"perturbation/looped/go/declined": "the base's do/ tree already errs\n"}, "perturbation/looped/go/in/")
	s.fails(s.normal("perturbations"), makes)
	s.edit(twice, "remove the line", drop("gaps"))
	s.passes(s.update("perturbations"))
	s.hasSections(twice, map[string]string{"perturbation/looped/go/in/do/error": "A1 -> A1: cycle\n"}, "perturbation/looped/go/declined")
	s.passes(s.normal("perturbations"))
	s.done()
}

// TestPerturbationMorphisms: a morphism is a test on every variant too:
// resolve errs on each of looped's variants, which give circular, and
// the input stops at parse, on a variant it errs on, before the hypercases past
// it.
func TestPerturbationMorphisms(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.removeArchive("testdata/script/errs.txtar", "")
	s.removeArchive("testdata/script/garbled.txtar", "")
	s.edit(twice, "a hand-written variant parse errs on", func(a *archive.Archive) {
		set("variant/bad/about", "parse errs on the variant.\n")(a)
		set("variant/bad/flaws", "malformed\n")(a)
		set("variant/bad/in/parse/error", "A1: not a number\n")(a)
	})
	r := s.update("tr-ladder")
	s.passes(r)
	s.contains(r, "script/twice/variant/bad: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input.")
	s.hasSections(twice, map[string]string{
		"variant/bad/out/parse/go/error.txt":              "A1: not a number\n",
		"perturbation/looped/go/out/resolve/go/error.txt": "A1 -> A1: cycle\n",
		"out/parse/go/inputs":                             "",
		"out/resolve/go/inputs":                           "",
		"perturbation/upper/go/out/parse/go/inputs":       "",
		"perturbation/upper/go/out/resolve/go/inputs":     "",
	}, "perturbation/upper/go/out/", "out/")
	s.passes(s.normal("tr-ladder"))
	s.done()
}

// TestPerturbationExpectedErrors: a perturbation's variant states what the
// perturbation gives and keeps, so a failure of a test that read the
// variant's flaws says what the variant states, and names the
// perturbation's jenny, Gives and Keeps, where a hypercase's names its
// flaws.
func TestPerturbationExpectedErrors(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	r := s.update("tr-flaws")
	s.fails(r,
		"script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1 -> A1: cycle\n    The variant states what looped gives, and each flaw it keeps that the base states. Here, that is nothing.\n    Fix the code or the test, or looped's jenny, Gives or Keeps.",
		"script/twice/perturbation/upper/go: Uppercases every file under do/out/.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      no error, and the input states one of circular, dangling\n    The variant states what upper gives, and each flaw it keeps that the base states. Here, that is circular.\n    Fix the code or the test, or upper's jenny, Gives or Keeps.")
	s.lacks(r, "the input's flaws", "state the flaw on the input")
	s.done()
}

// TestPerturbationsShared: one package owns each perturbation, and writes and
// judges its variants' inputs. Every package that runs the type runs each
// variant's hypercases: an update on what the perturbation makes, and a normal run
// on the committed inputs.
func TestPerturbationsShared(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", true))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\n",
		"perturbation/looped/go/out/copy/go/error.txt": "A1 -> A1: cycle\n",
	})
	s.passes(s.normal("perturbations"))
	s.passes(s.run("b", "tr-b", false))

	s.edit(twice, "edit upper's input by hand", set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n"))
	b := s.run("b", "tr-b", false)
	s.fails(b, "perturbation/upper/out/copy/values.txt differs (-golden +got):",
		"A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n- A1 SEVEN\n+ A1 SIX\nThe module's update, FIXTURE_UPDATE_GOLDEN=1 go test ./..., rewrites them, in the package that owns upper.")
	s.lacks(b, "differs from its committed inputs")
	// b's update runs the hypercases on what upper makes, and leaves the inputs
	// to upper's owner, so b's normal run fails until the owner's update
	// rewrites them.
	s.passes(s.run("b", "tr-b", true))
	s.hasSections(twice, map[string]string{"perturbation/upper/go/in/do/out/values.txt": "A1 SEVEN\n", "perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\n"})
	s.fails(s.run("b", "tr-b", false), "perturbation/upper/out/copy/values.txt differs (-golden +got):")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", false))
	s.done()
}

// TestPerturbationJennyChanges: when a perturbation's jenny changes, every
// package's update runs the hypercases on the variant it now makes, so the
// module's update settles in one pass, in either order or at once. Another
// package's update alone leaves its normal run failing on the inputs the
// archive holds, and the failure names the module's update.
func TestPerturbationJennyChanges(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", true))
	before := s.merged(twice)

	// upper's jenny now doubles what it uppercases. b's update alone
	// writes its hypercases on what upper makes, and b's normal run, on the
	// committed inputs, fails and names the module's update.
	s.passes(s.run("b", "tr-b-jenny", true))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/in/do/out/values.txt":   "A1 SIX\n",
		"perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\nA1 SIX\n",
	})
	s.fails(s.run("b", "tr-b-jenny", false), "perturbation/upper/out/copy/values.txt differs (-golden +got):",
		"A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n  A1 SIX\n+ A1 SIX\nThe module's update, FIXTURE_UPDATE_GOLDEN=1 go test ./..., rewrites them, in the package that owns upper.")
	// The rest of the module's update, the owner's, settles it.
	s.passes(s.update("tr-jenny"))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/in/do/out/values.txt":   "A1 SIX\nA1 SIX\n",
		"perturbation/upper/go/out/echo/go/values.txt": "A1 SIX\nA1 SIX\n",
		"perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\nA1 SIX\n",
	})
	settled := s.merged(twice)
	s.passes(s.normal("tr-jenny"))
	s.passes(s.run("b", "tr-b-jenny", false))

	// From before the change, one pass of the module's update settles it
	// with the owner first too, and with both at once.
	s.restoreMerged(twice, before, "restore the archive from before the jenny changed")
	s.passes(s.update("tr-jenny"))
	// The owner's update alone rewrites the inputs, so its normal run,
	// which reads them, passes.
	s.passes(s.normal("tr-jenny"))
	s.passes(s.run("b", "tr-b-jenny", true))
	s.sameMerged(twice, settled)
	s.restoreMerged(twice, before, "restore the archive from before the jenny changed")
	for _, r := range s.parallel(childRun{".", "tr-jenny", true}, childRun{"b", "tr-b-jenny", true}) {
		s.passes(r)
	}
	s.sameMerged(twice, settled)
	// A further pass changes nothing.
	s.passes(s.update("tr-jenny"))
	s.passes(s.run("b", "tr-b-jenny", true))
	s.sameMerged(twice, settled)
	s.passes(s.normal("tr-jenny"))
	s.passes(s.run("b", "tr-b-jenny", false))
	s.done()
}

// TestPerturbationJennyKnownGap: a known gap is the exception to one pass of
// the module's update settling a jenny's change. No update writes it, so
// when the change moves its output, every update of the package that owns
// its test fails on it, and so does each of that package's normal runs
// once the perturbation's owner has rewritten the inputs. Before that, the
// hypercase reads the old inputs, and that package's run of the known gap
// passes, while the perturbation owner's normal run fails on the inputs,
// which differ from what the perturbation makes. It fails until a person
// deletes its files, or fixes its test and removes its gap, and then
// the package that owns its test runs its update, which writes the hypercase,
// and removes the failure file of one whose test passes. Until then, that
// package's normal run still fails on it, since no other package's update
// writes it.
func TestPerturbationJennyKnownGap(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.removeArchive("testdata/script/errs.txtar", "leave twice, whose known gaps this follows")
	s.removeArchive("testdata/script/garbled.txtar", "leave twice, whose known gaps this follows")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.edit(twice, "mark upper's hypercases of echo and copy, whose tests fail on what upper makes", func(a *archive.Archive) {
		insert("in/do/fail-on/copy", "SIX\n", "in/do/out/")(a)
		insert("in/do/fail-on/echo", "SIX\n", "in/do/out/")(a)
		insert("gaps", "perturbation/upper/go echo/go Waits on sheets#9.\nperturbation/upper/go copy/go Waits on sheets#10.\n", "out/")(a)
	})
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", true))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/out/echo/go/failure": "values.txt contains SIX\n",
		"perturbation/upper/go/out/copy/go/failure": "values.txt contains SIX\n",
	}, "out/echo/go/failure", "out/copy/go/failure")
	s.passes(s.normal("perturbations"))
	s.passes(s.run("b", "tr-b", false))

	// upper's jenny now doubles what it uppercases. b's update fails on
	// its known gap, and b's normal run, on the old inputs, passes it.
	known := func(test, line string) string {
		return fmt.Sprintf("script/twice/perturbation/upper/go: Uppercases every file under do/out/.\n    %s: Does what the input's do/ tree says.\n    gaps, line %s, marks the hypercase: \"perturbation/upper/go %s Waits on sheets#", test, line, archive.NewTestID(test, lang.Go))
	}
	s.fails(s.run("b", "tr-b-jenny", true), known("copy", "2"))
	r := s.run("b", "tr-b-jenny", false)
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/script/twice/perturbation/upper/go/copy")
	// The owner's normal run, on the old inputs too, passes its known
	// gap, and fails on the inputs.
	r = s.normal("tr-jenny")
	s.fails(r, "upper's variant of the base differs from its committed inputs:", "--- PASS: TestCorpus/script/twice/perturbation/upper/go/echo")
	s.lacks(r, "marks the hypercase: \"")

	// The owner's update rewrites the inputs, and leaves its known gap.
	s.fails(s.update("tr-jenny"), known("echo", "1"))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/in/do/out/values.txt":   "A1 SIX\nA1 SIX\n",
		"perturbation/upper/go/out/echo/go/values.txt": "A1 SIX\n",
		"perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\n",
	})
	s.fails(s.update("tr-jenny"), known("echo", "1"))
	s.fails(s.normal("tr-jenny"), known("echo", "1"))
	s.fails(s.run("b", "tr-b-jenny", false), known("copy", "2"))

	// A person deletes the files of echo's known gap alone. The root
	// package's normal run fails on the hypercase, and b's update, which fails
	// on its own known gap, leaves echo's unwritten too.
	echoMissing := "echo: Does what the input's do/ tree says.\n    perturbation/upper/out/echo/failure has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read it before committing.\n    perturbation/upper/out/echo/inputs has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read it before committing.\n    perturbation/upper/out/echo/outcome has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read it before committing.\n    perturbation/upper/out/echo/values.txt has no golden."
	bothGaps := s.merged(twice)
	s.edit(twice, "delete upper's known gap of echo", drop("perturbation/upper/go/out/echo/go/"))
	s.fails(s.normal("tr-jenny"), echoMissing)
	s.fails(s.run("b", "tr-b-jenny", true), known("copy", "2"))
	s.hasSections(twice, nil, "perturbation/upper/go/out/echo/go/")
	s.restoreMerged(twice, bothGaps, "restore echo's known gap")

	// A person deletes the files of echo's known gap, and fixes copy's
	// test and removes its gap, so no package's update fails on a
	// known gap. Each package's normal run fails on its own hypercase until its
	// update writes it, and the other package's update, which passes,
	// leaves that hypercase as it is: first with the root package's update
	// first, then with b's. b's update removes copy's failure file.
	s.edit(twice, "delete upper's known gap of echo, and close copy's gap", func(a *archive.Archive) {
		drop("perturbation/upper/go/out/echo/go/")(a)
		drop("in/do/fail-on/copy")(a)
		set("gaps", "perturbation/upper/go echo/go Waits on sheets#9.\n")(a)
	})
	edited := s.merged(twice)
	copyDiffers := "perturbation/upper/out/copy/values.txt differs (-golden +got):"
	s.fails(s.normal("tr-jenny"), echoMissing)
	s.fails(s.run("b", "tr-b-jenny", false), copyDiffers)
	s.passes(s.update("tr-jenny"))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/out/echo/go/values.txt": "A1 SIX\nA1 SIX\n",
		"perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\n",
	})
	s.fails(s.run("b", "tr-b-jenny", false), copyDiffers)
	s.passes(s.run("b", "tr-b-jenny", true))
	s.hasSections(twice, map[string]string{"perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\nA1 SIX\n"}, "perturbation/upper/go/out/copy/go/failure")
	s.passes(s.normal("tr-jenny"))
	s.passes(s.run("b", "tr-b-jenny", false))

	s.restoreMerged(twice, edited, "restore the edited archive, for b's update first")
	s.passes(s.run("b", "tr-b-jenny", true))
	s.hasSections(twice, map[string]string{"perturbation/upper/go/out/copy/go/values.txt": "A1 SIX\nA1 SIX\n"}, "perturbation/upper/go/out/echo/go/", "perturbation/upper/go/out/copy/go/failure")
	s.fails(s.normal("tr-jenny"), echoMissing)
	s.passes(s.update("tr-jenny"))
	s.hasSections(twice, map[string]string{"perturbation/upper/go/out/echo/go/values.txt": "A1 SIX\nA1 SIX\n"})
	s.passes(s.normal("tr-jenny"))
	s.passes(s.run("b", "tr-b-jenny", false))
	s.done()
}

// TestPerturbationStaleInputs: another package's normal run on a variant
// whose committed inputs differ from what its perturbation makes notes it
// once for the variant, however a hypercase fails: here a test that fails, a
// probe that says no with no reason, and a known gap. The variant's note
// says what an update does with the inputs, and each hypercase's own note what
// it does with the hypercase, which it runs on what the perturbation makes,
// whether or not a gap marks it, so the variant's note names no
// hypercase.
func TestPerturbationStaleInputs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", true))
	settled := s.merged(twice)
	const restaged = "FIXTURE_UPDATE_GOLDEN=1 go test ./... runs copy on another value than this run: it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs. Run it, fix what it reports, and read the diff before committing."

	s.edit(twice, "add a fatal instruction to upper's input by hand", insert("perturbation/upper/go/in/do/fatal", "stop\n", "perturbation/upper/go/in/do/out/"))
	s.fails(s.run("b", "tr-b", false), "copy failed:\n  stop\n"+restaged,
		"A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/fatal is no longer made\nThe module's update, FIXTURE_UPDATE_GOLDEN=1 go test ./..., rewrites them, in the package that owns upper.")

	s.restoreMerged(twice, settled, "restore the settled archive")
	s.passes(s.run("b", "tr-b-probe", true))
	s.edit(twice, "add an empty probe instruction to upper's input by hand", insert("perturbation/upper/go/in/do/probe", "", "perturbation/upper/go/out/"))
	s.fails(s.run("b", "tr-b-probe", false), "copy's probe said the input isn't for it, and gave no reason.",
		"A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/probe is no longer made\nThe module's update, FIXTURE_UPDATE_GOLDEN=1 go test ./..., rewrites them, in the package that owns upper.")

	// A known gap's own note says the update runs it on what upper
	// makes.
	s.restoreMerged(twice, settled, "restore the settled archive")
	s.edit(twice, "mark upper's hypercase of copy, whose test fails on what upper makes, and delete its files", func(a *archive.Archive) {
		insert("in/do/fail-on/copy", "A1\n", "in/do/out/")(a)
		insert("gaps", "perturbation/upper/go copy/go Waits on sheets#9.\n", "out/")(a)
		drop("perturbation/upper/go/out/copy/go/")(a)
	})
	s.passes(s.run("b", "tr-b", true))
	s.edit(twice, "edit upper's input by hand", set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n"))
	const rewrites = "The module's update, FIXTURE_UPDATE_GOLDEN=1 go test ./..., rewrites them, in the package that owns upper. If no package owns upper, no update rewrites the inputs.\n"
	r := s.run("b", "tr-b", false)
	s.fails(r, "gaps, line 1, marks the hypercase: \"perturbation/upper/go copy/go Waits on sheets#9.\"\nIts committed files record today's behavior, and the run now produces different ones:\nperturbation/upper/out/copy/values.txt differs (-committed +got):\n- A1 SIX\n+ A1 SEVEN\n"+restaged,
		"A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n- A1 SEVEN\n+ A1 SIX\n"+rewrites)
	s.lacks(r, "known gaps", "copy's")

	// Only the hypercases that failed are noted: not a known gap that passes.
	s.restoreMerged(twice, settled, "restore the settled archive")
	s.edit(twice, "mark upper's hypercase of keep, whose test fails on what upper makes", func(a *archive.Archive) {
		insert("in/do/fail-on/keep", "A1\n", "in/do/out/")(a)
		insert("gaps", "perturbation/upper/go keep/go Waits on sheets#10.\n", "out/")(a)
	})
	s.passes(s.run("b", "tr-b-keep", true))
	s.edit(twice, "mark upper's hypercase of copy too, and add a probe instruction to upper's input by hand", func(a *archive.Archive) {
		set("gaps", "perturbation/upper/go copy/go Waits on sheets#9.\nperturbation/upper/go keep/go Waits on sheets#10.\n")(a)
		insert("perturbation/upper/go/in/do/probe", "not for copy\n", "perturbation/upper/go/out/")(a)
	})
	r = s.run("b", "tr-b-keep", false)
	s.fails(r, "gaps, line 1, marks the hypercase, and copy's probe says the input isn't for it: not for copy", rewrites)
	s.lacks(r, "keep:", "--- FAIL: TestCorpus/script/twice/perturbation/upper/go/keep")
	s.done()
}

// TestPerturbationUnowned: a perturbation's variants' inputs are in the
// harness directory of the package that owns it, so where no package
// does, none has them: every package runs the variants' hypercases on what the
// perturbation makes, and the registries disagree, which every normal run
// says. Here the root package gives its perturbations up, and its update
// removes their variants' inputs from its harness directory. Inputs a
// person writes there are a stale entry, which the root package's normal
// run fails on, b's runs don't read, and the root package's update
// removes. So it is when the owner dropped the perturbation from Own
// (TestPerturbationOwnerDropped), once its update runs; until then that
// package's normal run fails on its registry. With no root-package
// check registered, the normal run says so all the same
// (TestPerturbationUnownedNoRootCheck).
func TestPerturbationUnowned(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", true))
	// The root package gives up its perturbations, and its update records it.
	s.passes(s.update("tr-unowned"))
	s.hasSections(twice, nil, "perturbation/upper/go/in/", "perturbation/looped/go/in/")
	unowned := "the registries of the module-root corpus disagree: the perturbation upper/go, of testdata/script/, is owned by no package"
	s.fails(s.normal("tr-unowned"), unowned)
	r := s.run("b", "tr-b", false)
	s.fails(r, unowned)
	s.contains(r, "--- PASS: TestCorpus/script/twice/perturbation/upper/go/copy")

	s.edit(twice, "write upper's input by hand", set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n"))
	s.fails(s.normal("tr-unowned"), unowned, "testdata/hypercase/go/_top/script/twice.hypercase/perturbation/upper/in/ is left by an update, and no update of the package writes it any longer: the package doesn't own the perturbation upper, so its update writes none of its variants' inputs.")
	r = s.run("b", "tr-b", false)
	s.fails(r, unowned)
	s.contains(r, "--- PASS: TestCorpus/script/twice/perturbation/upper/go/copy")
	s.lacks(r, "perturbation/upper/out/copy/values.txt differs")
	s.passes(s.update("tr-unowned"))
	s.hasSections(twice, nil, "perturbation/upper/go/in/")
	s.done()
}

// TestPerturbationUnownedNoRootCheck: a perturbation no package owns is
// registries that disagree, and fails every normal run, with no
// root-package check registered as with one. While the registries
// disagree, the run says nothing of the missing check. No harness
// directory has the variant's inputs in either state, and every package
// runs its hypercases on what the perturbation makes.
func TestPerturbationUnownedNoRootCheck(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b", true))
	// The root package gives up its perturbations and the root-package check.
	s.passes(s.update("tr-unowned-noroot"))
	missing := "no go registry records a root-package check"
	unowned := "the registries of the module-root corpus disagree: the perturbation upper/go, of testdata/script/, is owned by no package"
	r := s.normal("tr-unowned-noroot")
	s.fails(r, unowned)
	s.lacks(r, missing)
	r = s.run("b", "tr-b", false)
	s.fails(r, unowned)
	s.contains(r, "--- PASS: TestCorpus/script/twice/perturbation/upper/go/copy")
	s.lacks(r, missing)
	s.hasSections(twice, nil, "perturbation/upper/go/in/")

	// The root package registers the check again, and the run reports
	// upper as before.
	s.passes(s.update("tr-unowned"))
	r = s.normal("tr-unowned")
	s.fails(r, unowned)
	s.lacks(r, missing)
	s.hasSections(twice, nil, "perturbation/upper/go/in/")
	s.done()
}

// TestPerturbationOwnerUntested: a registry in a package with no _test.go
// records what no test runs, so the run refuses it, each such registry
// when two packages lose their tests, and says nothing of the
// perturbation the registry owns, which no other package owns. An update fails on such a registry not at all: it logs it,
// writes its outputs, and rewrites no variant's inputs of the
// perturbation, which the root package doesn't own.
func TestPerturbationOwnerUntested(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("tr-owns-looped"))
	s.passes(s.run("b", "tr-b-owns", true))
	s.passes(s.normal("tr-owns-looped"))
	s.passes(s.run("b", "tr-b-owns", false))

	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	refusedB := untestedRefusal("testdata/hypercase/go/b/registry.json")
	r := s.normal("tr-owns-looped")
	s.fails(r, refusedB)
	s.lacks(r, "is owned by no package")
	s.edit(twice, "edit upper's input by hand", set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n"))
	loggedB := updateRefusal("testdata/hypercase/go/b/registry.json: " + untestedWhy)
	r = s.update("tr-owns-looped")
	s.passes(r)
	s.contains(r, loggedB)
	s.hasSections(twice, map[string]string{"perturbation/upper/go/in/do/out/values.txt": "A1 SEVEN\n"})

	// A second package's registry records it too, and loses its tests.
	s.write("c/corpus_test.go", []byte(packageTestFile), "a package c over the corpus")
	r = s.run("c", "tr-b-owns", true)
	s.passes(r)
	s.contains(r, loggedB)
	s.remove("c/corpus_test.go", "remove c's tests, and leave its registry")
	r = s.normal("tr-owns-looped")
	s.fails(r, refusedB, untestedRefusal("testdata/hypercase/go/c/registry.json"))
	s.lacks(r, "is owned by no package")
	s.done()
}

// TestPerturbationListedUntested: of a perturbation that only packages
// with no _test.go file list, in their corpus types, the run refuses those
// packages' registries, as it does those of packages that only use a
// morphism, and reports nothing beyond.
func TestPerturbationListedUntested(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	// The root package registers no corpus type, and b lists upper and
	// looped, and owns neither.
	s.passes(s.update("root-only"))
	s.passes(s.run("b", "tr-b", true))
	unowned := "the registries of the module-root corpus disagree: the perturbation upper/go, of testdata/script/, is owned by no package"
	s.fails(s.normal("root-only"), unowned)

	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	r := s.normal("root-only")
	s.fails(r, untestedRefusal("testdata/hypercase/go/b/registry.json"))
	s.lacks(r, "is owned by no package", "is left by an update", "lists a perturbation")
	s.done()
}

// TestPerturbationOwnerDropped: a package that drops a perturbation from Own,
// with no update, leaves its registry recording that it owns it, so every
// run, which reads the registries, still counts it as the owner. The state
// reports itself: the package's own normal run fails on its registry, and
// names the update, which removes the variant's inputs from the package's
// harness directory, after which every normal run reports the
// perturbation owned by no package.
func TestPerturbationOwnerDropped(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("tr-owns-looped"))
	s.passes(s.run("b", "tr-b-owns", true))
	s.passes(s.normal("tr-owns-looped"))

	// b drops upper from Own, and runs no update.
	s.fails(s.run("b", "tr-b", false), "testdata/hypercase/go/b/registry.json differs from what the package registers (-committed +registered):",
		"-           \"owned\": true\n+           \"owned\": false",
		"Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read the diff before committing.")
	s.passes(s.normal("tr-owns-looped"))
	s.passes(s.run("b", "tr-b", true))
	s.fails(s.normal("tr-owns-looped"), "the registries of the module-root corpus disagree: the perturbation upper/go, of testdata/script/, is owned by no package")
	s.fails(s.run("b", "tr-b", false), "the registries of the module-root corpus disagree: the perturbation upper/go, of testdata/script/, is owned by no package")
	s.hasSections(twice, nil, "perturbation/upper/go/in/")
	s.done()
}

// TestPerturbationOwners: a perturbation no package owns, or two own, and
// a corpus type two packages list differently, are registries that
// disagree, which fails the normal run.
func TestPerturbationOwners(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("tr-unowned"))
	s.passes(s.run("b", "tr-b", true))
	r := s.normal("tr-unowned")
	s.fails(r,
		disagree("the perturbation looped/go, of testdata/script/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.", "Give it to hypercase.Own in one package that registers its corpus type."),
		"the registries of the module-root corpus disagree: the perturbation upper/go, of testdata/script/, is owned by no package")
	s.passes(s.update("perturbations"))
	s.passes(s.run("b", "tr-b-owns", true))
	s.fails(s.normal("perturbations"), disagree("the perturbation upper/go, of testdata/script/, is owned by . and ./b. One package owns each perturbation.", "Own it in one of them."))
	s.passes(s.run("b", "tr-b-differs", true))
	s.fails(s.normal("perturbations"), "the registries of the module-root corpus disagree: the corpus directory script has two different corpus types:\n  . in go: hypercase_test.Script (github.com/sdboyer/hypercase_test.Script): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"; the perturbation looped: \"Adds do/error and resolve/error, so echo and resolve err as on a cycle.\", gives [circular], keeps [], with a probe; the perturbation upper: \"Uppercases every file under do/out/.\", gives [], keeps [circular dangling], with a probe\n  ./b in go: hypercase_test.Script (github.com/sdboyer/hypercase_test.Script): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"; the perturbation looped: \"Adds do/error and resolve/error, so echo and resolve err as on a cycle.\", gives [circular], keeps [], with a probe\n")
	s.done()
}

// TestPerturbationFailures: a perturbation that fails on a base, or makes a
// variant that can't be one, fails in the package that owns it, and is
// skipped in the others, in their updates and their normal runs.
func TestPerturbationFailures(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbation-failures")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	want := []string{
		"script/error/perturbation/poke/go: Adds do/out/p.txt.\n    poke failed on the base: poke: the base is too big\n    Fix its jenny, or make its probe decline such a base.",
		"script/panic/perturbation/poke/go: Adds do/out/p.txt.\n    poke panicked on the base: boom\n    Fix its jenny.",
		"script/same/perturbation/poke/go: Adds do/out/p.txt.\n    poke made an input view equal to the base's. A variant changes the base.\n    Make its probe decline such a base.",
		"script/flat/perturbation/poke/go: Adds do/out/p.txt.\n    poke made a variant with problems of form:\n      perturbation/poke/in/flat: an input belongs in a tree, as perturbation/poke/in/<tree>/<file>",
		"script/nest/perturbation/poke/go: Adds do/out/p.txt.\n    poke made an input view no file tree holds: it holds tr/nest, and tr/nest/x below it.\n    Fix its jenny.",
		"script/newline/perturbation/poke/go: Adds do/out/p.txt.\n    poke made a variant with problems of form:\n      \"perturbation/poke/in/do/out/a\\nb.txt\": a packed file can't have a member of that name: it has a newline, which would end the member's header",
		"script/probe-panic/perturbation/poke/go: Adds do/out/p.txt.\n    poke's probe panicked on the base: probe boom\n    Fix the probe.",
		"script/probe-none/perturbation/poke/go: Adds do/out/p.txt.\n    poke's probe said the base isn't for it, and gave no reason.\n    Fix the probe: when it says no, it says why.",
		"script/probe-lines/perturbation/poke/go: Adds do/out/p.txt.\n    poke's probe said the base isn't for it, and \"the base is\\ntoo small\" can't be a declined section's reason: a reason is one line, not empty, with no space at either end\n    Fix the probe.",
	}
	u := s.update("poke")
	s.fails(u, want...)
	// A member of a packed file is bytes of the length its header gives, so
	// a line shaped like a section marker is a line like any other, and its
	// name is any name, one a Go module can't have as a file's and one that
	// starts with the prefix of hypercase's temp files among them.
	s.contains(u, "--- PASS: TestCorpus/script/marker/perturbation/poke/go/echo", "--- PASS: TestCorpus/script/question/perturbation/poke/go/echo", "--- PASS: TestCorpus/script/temp/perturbation/poke/go/echo")
	s.fails(s.normal("poke"), append(want, "script/probe-no/perturbation/poke/go: poke declines the base: the base is too small")...)
	for _, a := range []string{"error", "same", "probe-no"} {
		s.catInput("testdata/script/" + a + ".txtar")
	}
	// A package that doesn't own the perturbation skips the variant on every
	// failure, in its update and in its normal run, and leaves the owner to
	// report why.
	var skipped []string
	for _, a := range []string{"error", "panic", "same", "flat", "nest", "newline", "probe-panic", "probe-none", "probe-lines"} {
		skipped = append(skipped, fmt.Sprintf("script/%s/%s: the perturbation poke failed on the base, and the package that owns it reports why.", a, archive.PerturbationID("poke", lang.Go)))
	}
	for _, update := range []bool{true, false} {
		b := s.run("b", "poke-b", update)
		s.passes(b)
		s.contains(b, skipped...)
	}
	s.done()
}

func TestPerturbationRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	for _, tt := range []struct{ reg, want string }{
		{"tr-bare", "panic: hypercase: Register was given the perturbation looped. List it in its corpus type's Perturbations, and pass it to hypercase.Own in the package that owns it."},
		{"tr-use", "panic: hypercase: hypercase.Use was given the perturbation looped. It takes morphisms only: every package that runs a corpus type runs its perturbations, from the type's declaration. Pass the perturbation to hypercase.Own in the package that owns it."},
		{"tr-own-twice", "panic: hypercase: the perturbation looped is given to hypercase.Own twice. Own it once."},
		{"tr-bad-name", `panic: hypercase: the corpus type hypercase_test.Script lists a perturbation named "Looped", which breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the perturbation.`},
		{"tr-two-names", "panic: hypercase: the corpus type hypercase_test.Script lists two perturbations named looped. Perturbation names are unique per corpus type; rename one."},
		{"tr-no-jenny", "panic: hypercase: the perturbation looped, of the corpus type hypercase_test.Script, has no Jenny. Give it the jenny that makes its variant's input view from the base's."},
		{"tr-gives-keeps", "panic: hypercase: the perturbation looped both gives and keeps circular. Every variant has a flaw the perturbation gives: list it in Gives alone."},
		{"tr-gives-twice", "panic: hypercase: the perturbation looped gives circular twice. List each flaw once."},
		{"tr-keeps-twice", "panic: hypercase: the perturbation upper keeps dangling twice. List each flaw once."},
		{"suite-variant", "panic: hypercase: the suite name variant is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the suite."},
		{"suite-perturbation", "panic: hypercase: the suite name perturbation is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the suite."},
		{"morphism-variant", "panic: hypercase: the morphism name variant is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the morphism."},
		{"morphism-perturbation", "panic: hypercase: the morphism name perturbation is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the morphism."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	s.done()
}

// TestPerturbationRelations: what relates a perturbation to the rest of the
// registrations is checked once initialization is over, before any hypercase
// runs.
func TestPerturbationRelations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	for _, tt := range []struct{ reg, want string }{
		{"tr-own-unlisted", "the package owns the perturbation upper, and the corpus type hypercase_test.Script lists no perturbation of that name.\nList the perturbation in the type's Perturbations, or remove it from hypercase.Own."},
		{"tr-own-no-type", "the package owns the perturbation looped, of the corpus type hypercase_test.Script, and registers no such corpus type.\nRegister the corpus type, which lists the perturbation in its Perturbations."},
		{"tr-own-differs", "the package owns a perturbation named looped that differs from the one the corpus type hypercase_test.Script lists.\nOwn the declaration the type lists: declare the perturbation once, and use that declaration in both places."},
		{"tr-unregistered-gives", "the perturbation looped, of the corpus type hypercase_test.Script, gives circular, and the package registers no flaw of that name.\nRegister the flaw, or remove it from looped's Gives."},
		{"tr-unregistered-keeps", "the perturbation upper, of the corpus type hypercase_test.Script, keeps circular, and the package registers no flaw of that name.\nRegister the flaw, or remove it from upper's Keeps."},
		{"tr-other-description", "the perturbation upper, of the corpus type hypercase_test.Script, keeps a flaw named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and list it in upper's Keeps."},
		{"tr-other-gives", "the perturbation looped, of the corpus type hypercase_test.Script, gives a flaw named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and list it in looped's Gives."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want, "No test runs until the registrations agree.")
		s.lacks(r, "TestCorpus/script/")
	}
	// A perturbation with no description fails the run, and its variants run.
	r := s.normal("tr-no-description")
	s.fails(r, "the perturbation looped, of the corpus type hypercase_test.Script, has no description.\nAdd one: it says what the perturbation changes, in prose, and it describes each variant the perturbation makes.")
	s.contains(r, "--- FAIL: TestCorpus/script/twice/perturbation/looped/go/echo")
	s.done()
}

// TestSharedGapsRanNothing: a hand-written variant's hypercase that a variant/*
// line marks by its committed failure stays marked when its test no
// longer runs, as everything that reads the archive sees it: where its
// probe skips it, the run fails the hypercase as one a gap marks and
// that ran nothing, and an update leaves its files as they are.
func TestSharedGapsRanNothing(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "probes")
	const negative = "testdata/script/negative.txtar"
	s.write(negative, []byte(`A1 is a negative number, on which echo errs.
-- in/do/error --
A1: unexpected "-"
-- gaps --
echo/go A negative number is valid. Waits on sheets#3.
variant/* echo/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo errs on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
`), "a base whose gap its variant shares")
	only := "-test.run=TestCorpus/script/negative/"
	s.contains(s.update("probe", only), "--- PASS: TestCorpus/script/negative/variant/doubled/echo")
	s.hasSections(negative, map[string]string{"variant/doubled/out/echo/go/failure": "an error, and the input states none of circular: A1: unexpected \"-\"\n"})
	s.edit(negative, "doubled's probe now skips its hypercase", insert("variant/doubled/in/do/probe", "B1 doubles nothing yet\n", "variant/doubled/in/do/out/"))
	marked := "script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    gaps, line 2, marks the hypercase, and echo's probe says the input isn't for it: B1 doubles nothing yet\n    Remove the line, or fix the probe."
	r := s.normal("probe", only)
	s.fails(r, marked)
	// The line marks doubled's hypercase, so it marks one.
	s.lacks(r, "and it marks none")
	before := s.merged(negative)
	s.fails(s.update("probe", only), marked)
	s.sameMerged(negative, before)

	// Where its committed outcome says panicked, the line doesn't mark
	// it, though its failure is the base's. Nothing panicked in this run,
	// which skipped the hypercase, so the line that marks none gives the run's
	// reason.
	s.edit(negative, "doubled's committed outcome says panicked", set("variant/doubled/out/echo/go/outcome", "panicked\n"))
	r = s.normal("probe", only)
	s.fails(r, "gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/go that the variant's own gaps don't mark fails with the base's failure.")
	s.lacks(r, "panicked too")
	// So it does where the probe panics: the hypercase's test didn't run, and
	// the hypercase reports the probe's panic.
	s.edit(negative, "doubled's probe now panics", seq(drop("variant/doubled/in/do/probe"), insert("variant/doubled/in/do/probe-panic", "probe boom\n", "variant/doubled/in/do/out/")))
	r = s.normal("probe", only)
	s.fails(r, "echo's probe panicked: probe boom", "gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/go that the variant's own gaps don't mark fails with the base's failure.\n    If no variant shares the base's gap, remove the line.")
	s.lacks(r, "panicked too")
	s.restoreMerged(negative, before, "put it back")

	// So does a probe that says no with no reason, which the run fails.
	s.edit(negative, "doubled's probe now says no with no reason", set("variant/doubled/in/do/probe", ""))
	probeFailed := "script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    echo's probe said the input isn't for it, and gave no reason.\n    Fix the probe: when it says no, it says why.\n"
	r = s.normal("probe", only)
	s.fails(r, probeFailed)
	s.lacks(r, "and it marks none")
	before = s.merged(negative)
	s.fails(s.update("probe", only), probeFailed)
	s.sameMerged(negative, before)

	// And one whose probe panics: the line marks the hypercase by its
	// committed files, as it would the hypercase of an own line, so the run
	// fails the hypercase as a known gap whose run differs.
	s.edit(negative, "doubled's probe now panics", seq(drop("variant/doubled/in/do/probe"), insert("variant/doubled/in/do/probe-panic", "probe boom\n", "variant/doubled/in/do/out/")))
	r = s.normal("probe", only)
	s.fails(r, "script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    gaps, line 2, marks the hypercase: \"variant/* echo/go A negative number is valid. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/doubled/out/echo/error.txt differs (-committed +got):")
	s.lacks(r, "and it marks none", "echo's probe panicked")
	s.edit(negative, "doubled's own line marks the hypercase", insert("variant/doubled/gaps", "echo/go A negative number is valid. Waits on sheets#3.\n", "variant/doubled/in/"))
	r = s.normal("probe", only)
	s.fails(r, "variant/doubled/gaps, line 1, marks the hypercase: \"echo/go A negative number is valid. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/doubled/out/echo/error.txt differs (-committed +got):")
	s.lacks(r, "echo's probe panicked")

	// A base whose probe panics ran nothing, and its test didn't panic.
	const probed = "testdata/script/probed.txtar"
	s.write(probed, []byte(`A1 is a negative number, on which echo's probe panics.
-- in/do/probe-panic --
unexpected "-"
-- gaps --
echo/go A negative number is valid. Waits on sheets#3.
variant/* echo/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo's probe panics as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
`), "a base whose probe panics, as its variant's does")
	r = s.normal("probe", "-test.run=TestCorpus/script/probed/")
	s.fails(r, "gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/go ran nothing, and commits no failure.\n    Fix what keeps the base's hypercase from running, or remove the line.")
	s.lacks(r, "panicked without failing", "If the gap is closed")

	// A -run that leaves the base's hypercase out doesn't say it ran nothing.
	r = s.normal("probe", "-test.run=TestCorpus/script/probed/variant/")
	s.fails(r, "gaps, line 2, marks the hypercase of echo/go in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/go commits no failure, and this run left it out.\n    Run the base's hypercase too, to learn why.")
	s.lacks(r, "ran nothing", "If the gap is closed")
	s.done()
}

// TestSharedGapsStopped: where the input stops before a hand-written
// variant's hypercase, the base's variant/* line marks it by its committed
// failure, as everything that reads the archive does, so the update keeps
// its files and the run fails it as a marked hypercase that ran nothing; and so
// it does where the input stops before the base's hypercase too, with no
// committed failure of the base's lost, and where the base's hypercase passes,
// whose closed line keeps its committed failure, so that a second update
// changes nothing.
func TestSharedGapsStopped(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	const neg = "testdata/script/neg.txtar"
	s.write(neg, []byte(`A1 is a negative number, on which evaluate fails.
-- in/evaluate/errorf --
A1: unexpected "-"
-- gaps --
evaluate/go A negative number is valid. Waits on sheets#3.
variant/* evaluate/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and evaluate fails on A1 as on the base.
-- variant/doubled/in/sheet/B1 --
=A1*2
`), "a base whose gap its variant shares")
	only := "-test.run=TestCorpus/script/neg/"
	s.update("ladder", only)
	s.catInput(neg)
	written := s.merged(neg)
	failure := "A1: unexpected \"-\"\n"
	s.hasSections(neg, map[string]string{"out/evaluate/go/failure": failure, "variant/doubled/out/evaluate/go/failure": failure})

	// The input stops at parse on doubled alone.
	s.edit(neg, "parse errs on doubled", seq(
		insert("variant/doubled/flaws", "malformed\n", "variant/doubled/in/sheet/B1"),
		insert("variant/doubled/in/parse/error", "B1: bad\n", "variant/doubled/out/")))
	stopped := "script/neg/variant/doubled: B1 doubles A1, and evaluate fails on A1 as on the base.\n    evaluate: Does what the input's evaluate/ tree says, from the stage it consumes.\n    gaps, line 2, marks the hypercase, and the input stopped at parse, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing.\n    Remove the line, or fix the morphism or the input."
	r := s.update("ladder", only)
	s.fails(r, stopped)
	s.lacks(r, "and it marks none")
	s.catInput(neg)
	s.hasSections(neg, map[string]string{"variant/doubled/out/evaluate/go/failure": failure})
	s.restoreMerged(neg, written, "put it back")

	// The input stops at parse on the base, and so on doubled, which keeps
	// the base's input.
	s.edit(neg, "parse errs on the base", seq(
		insert("flaws", "malformed\n", "gaps"),
		insert("in/parse/error", "A1: bad\n", "gaps"),
		insert("variant/doubled/flaws", "malformed\n", "variant/doubled/in/sheet/B1")))
	r = s.update("ladder", only)
	s.fails(r, stopped)
	s.lacks(r, "and it marks none")
	s.catInput(neg)
	s.hasSections(neg, map[string]string{"out/evaluate/go/failure": failure, "variant/doubled/out/evaluate/go/failure": failure})
	s.restoreMerged(neg, written, "put it back")

	// The base's hypercase passes, while the input stops before doubled's. The
	// base's closed line keeps its hypercase as committed, with its failure,
	// so the variant/* line still marks doubled's hypercase, and a second
	// update changes nothing.
	s.edit(neg, "the base's hypercase passes, and parse errs on doubled", seq(
		drop("in/evaluate/errorf"),
		insert("variant/doubled/flaws", "malformed\n", "variant/doubled/in/sheet/B1"),
		insert("variant/doubled/in/parse/error", "B1: bad\n", "variant/doubled/out/")))
	r = s.update("ladder", only)
	s.fails(r, stopped)
	s.lacks(r, "and it marks none")
	s.hasSections(neg, map[string]string{"out/evaluate/go/failure": failure, "variant/doubled/out/evaluate/go/failure": failure})
	before := s.merged(neg)
	s.fails(s.update("ladder", only), stopped)
	s.sameMerged(neg, before)
	s.done()
}
