package hypercase_test

import (
	"bytes"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/rootlock"
)

// Where an update writes: everything it writes is under
// testdata/hypercase/<lang>/<harness>/ at the top of the repository, its
// package's harness directory, and people write the rest, the archives
// included. Each test here is one of the things that layout is for.

// topHarness is the name of the harness directory of the package at the
// top of the repository.
const topHarness = "~"

// harnessDir is the harness directory of the Go package at dir, from the
// top of the repository, with a final slash.
func harnessDir(dir string) string {
	name := topHarness
	if dir != "." && dir != "" {
		name = strings.ReplaceAll(dir, "/", "~")
	}
	return "testdata/hypercase/go/" + name + "/"
}

// subtreeRegistrations are the declaration sets of the tests of where an
// update writes, by name.
var subtreeRegistrations = map[string]func(){
	// merge-do, merge-alt and merge-other are one package at three
	// revisions of its code: echo follows the input's do/, alt/ or other/
	// tree, so the same input gives each its own outputs.
	"merge-do":    func() { hypercase.Register(project, rootPkg, scriptType, own(echo)) },
	"merge-alt":   func() { hypercase.Register(project, rootPkg, scriptType, own(steered[Script]("echo", "alt"))) },
	"merge-other": func() { hypercase.Register(project, rootPkg, scriptType, own(steered[Script]("echo", "other"))) },

	// The fixture strip's packages, with a test, a check or an owner
	// changed.
	"strip-b-nolist":  func() { stripB(exportType, own(evaluate, louder, exportCheck)) },
	"strip-b-nocheck": func() { stripB(exportType, own(evaluate, list, louder)) },
	"strip-a-list":    func() { chain(project, exportType, own(importConverter, parse, resolve, casesCheck, list)) },

	// The fixture strip's packages, each running its inputs at once.
	"strip-a-concurrent": func() {
		chain(project, hypercase.ConcurrentInputs(), exportType, own(importConverter, parse, resolve, casesCheck))
	},
	"strip-b-concurrent": func() {
		hypercase.Register(append([]any{project, hypercase.ConcurrentInputs(), scriptType, exportType, hypercase.Use(importConverter, parse, resolve), own(evaluate, list, louder, exportCheck)}, chainFlaws...)...)
	},
}

// changedSince returns the sandbox's files that differ from a snapshot:
// added, removed or changed, sorted, outside .git/.
func (s *sandbox) changedSince(before map[string][]byte) []string {
	s.t.Helper()
	after := s.snapshot()
	var changed []string
	for p, data := range before {
		if got, ok := after[p]; !ok || !bytes.Equal(got, data) {
			changed = append(changed, p)
		}
	}
	for p := range after {
		if _, ok := before[p]; !ok {
			changed = append(changed, p)
		}
	}
	changed = slices.DeleteFunc(changed, func(p string) bool { return strings.HasPrefix(p, ".git/") })
	slices.Sort(changed)
	return changed
}

// changesOnlyUnder checks every file that differs from a snapshot is
// below one of the directories, or is one of the files, prefixes names,
// and that some file does.
func (s *sandbox) changesOnlyUnder(before map[string][]byte, what string, prefixes ...string) []string {
	s.t.Helper()
	changed := s.changedSince(before)
	if len(changed) == 0 {
		s.t.Errorf("%s changed no file", what)
	}
	for _, p := range changed {
		if !slices.ContainsFunc(prefixes, func(pre string) bool { return strings.HasPrefix(p, pre) }) {
			s.t.Errorf("%s changed %s, which is under none of %s", what, p, strings.Join(prefixes, ", "))
		}
	}
	fmt.Fprintf(&s.transcript, "# %s changed:\n", what)
	for _, p := range changed {
		fmt.Fprintf(&s.transcript, "#   %s\n", p)
	}
	return changed
}

// filesUnder returns the sandbox's files below a directory, by slash path
// from the sandbox, sorted.
func (s *sandbox) filesUnder(dir string) []string {
	s.t.Helper()
	var files []string
	err := filepath.WalkDir(s.path(dir), func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		rel, _ := filepath.Rel(s.dir, p)
		files = append(files, filepath.ToSlash(rel))
		return nil
	})
	if err != nil && !os.IsNotExist(err) {
		s.t.Fatal(err)
	}
	return files
}

// noneMatch checks no file under the sandbox's testdata/hypercase/ has a
// path with part in it.
func (s *sandbox) noneMatch(part, why string) {
	s.t.Helper()
	for _, p := range s.filesUnder("testdata/hypercase") {
		if strings.Contains(p, part) {
			s.t.Errorf("%s is left, and %s", p, why)
		}
	}
}

// someMatch checks some file under the sandbox's testdata/hypercase/ has a
// path with part in it.
func (s *sandbox) someMatch(part, why string) {
	s.t.Helper()
	if !slices.ContainsFunc(s.filesUnder("testdata/hypercase"), func(p string) bool { return strings.Contains(p, part) }) {
		s.t.Errorf("no file under testdata/hypercase/ has %s in its path, and %s", part, why)
	}
}

// bytesAre checks a file in the sandbox has exactly the bytes want.
func (s *sandbox) bytesAre(rel string, want string) {
	s.t.Helper()
	got, err := os.ReadFile(s.path(rel))
	if err != nil {
		s.t.Errorf("%s should have been written: %v", rel, err)
		return
	}
	if string(got) != want {
		s.t.Errorf("%s is %q, want %q", rel, got, want)
	}
}

// removeAll removes a directory in the sandbox, as a person does, and
// notes it.
func (s *sandbox) removeAll(rel, why string) {
	s.t.Helper()
	if err := os.RemoveAll(s.path(rel)); err != nil {
		s.t.Fatal(err)
	}
	fmt.Fprintf(&s.transcript, "$ rm -r %s  # %s\n", rel, why)
}

// gitMay runs git in the sandbox as git does, records it, and reports
// whether it exited 0.
func (s *sandbox) gitMay(args ...string) (string, bool) {
	s.t.Helper()
	cmd := exec.Command("git", args...)
	cmd.Dir = s.dir
	cmd.Env = gittest.Env()
	out, err := cmd.CombinedOutput()
	if _, ok := err.(*exec.ExitError); err != nil && !ok {
		s.t.Fatalf("git %s: %v", strings.Join(args, " "), err)
	}
	fmt.Fprintf(&s.transcript, "$ git %s\n%s", strings.Join(args, " "), out)
	if err != nil {
		fmt.Fprintf(&s.transcript, "[exit %d]\n", err.(*exec.ExitError).ExitCode())
	}
	return string(out), err == nil
}

// attributes is the .gitattributes of a repository that runs hypercase:
// neither an archive nor what an update writes is text whose line ends git
// changes, and what an update writes is generated.
const attributes = "* text=auto eol=lf\n*.txtar -text\ntestdata/hypercase/** -text linguist-generated\n"

// mergeArchive is the input of the merge tests: three trees of
// instructions, which echo follows one at a time, at each revision of the
// package's code.
const (
	mergeArchive = "testdata/script/twice.txtar"
	mergeInput   = "A1 is twice B1, which each tree of instructions says another way.\n-- in/alt/out/values.txt --\nA1 6.0\n-- in/do/out/values.txt --\nA1 6\n-- in/other/out/values.txt --\nA1 six\n"
)

// conflicts returns the paths git left unmerged.
func (s *sandbox) conflicts() []string {
	s.t.Helper()
	out := s.git("diff", "--name-only", "--diff-filter=U")
	return strings.Fields(out)
}

// conflictedSections returns the names of the sections of an archive
// that a conflict of git's merge is in: for each region between <<<<<<<
// and >>>>>>>, the section the region starts in and each section a marker
// inside it begins.
func conflictedSections(data []byte) []string {
	var names []string
	current := ""
	inside := false
	for _, line := range strings.Split(string(data), "\n") {
		switch {
		case strings.HasPrefix(line, "<<<<<<< "):
			inside = true
			names = append(names, current)
		case strings.HasPrefix(line, ">>>>>>> "):
			inside = false
		case strings.HasPrefix(line, "-- ") && strings.HasSuffix(line, " --"):
			current = strings.TrimSuffix(strings.TrimPrefix(line, "-- "), " --")
			if inside {
				names = append(names, current)
			}
		}
	}
	return names
}

// TestMergeConflictsSortByPath: a merge conflict under testdata/hypercase/
// is over what an update wrote, and is resolved by taking main's side and
// running the update; a conflict in an archive is over an input. A branch
// is one revision of the code under test or of the input, and the update
// at it; main is merged into the branch, as a person brings a branch up to
// date.
func TestMergeConflictsSortByPath(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		name, why             string
		mainCode, branchCode  string // the registrations at main's and the branch's tips
		mainInput, branchEdit string // the input's do/ line at each tip, or "" for the base's
	}{
		{"outputs", "main and the branch each change the code, and so the outputs", "merge-alt", "merge-other", "", ""},
		{"input-on-branch", "main changes the code; the branch changes the input", "merge-alt", "merge-do", "", "A1 7\n"},
		{"input-on-both", "main and the branch each change the input", "merge-do", "merge-do", "A1 8\n", "A1 7\n"},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			s := newSandbox(t, "empty")
			s.note(tt.why)
			s.write(".gitattributes", []byte(attributes), "what the repository says of its files")
			s.write(mergeArchive, []byte(mergeInput), "an input")
			s.passes(s.update("merge-do"))
			s.commit("the base")
			s.git("checkout", "-q", "-b", "branch")
			if tt.branchEdit != "" {
				s.edit(mergeArchive, "change the input on the branch", set("in/do/out/values.txt", tt.branchEdit))
			}
			s.passes(s.update(tt.branchCode))
			s.commit("the branch")
			s.git("checkout", "-q", "main")
			if tt.mainInput != "" {
				s.edit(mergeArchive, "change the input on main", set("in/do/out/values.txt", tt.mainInput))
			}
			s.passes(s.update(tt.mainCode))
			s.commit("main")
			s.git("checkout", "-q", "branch")

			if _, ok := s.gitMay("merge", "-q", "main"); ok {
				t.Fatal("main merged into the branch with no conflict")
			}
			conflicts := s.conflicts()
			var inArchives []string
			for _, p := range conflicts {
				switch {
				case strings.HasPrefix(p, "testdata/hypercase/"):
				case strings.HasSuffix(p, ".txtar"):
					inArchives = append(inArchives, p)
					for _, name := range conflictedSections(s.read(p)) {
						if !archive.HandWritten(name) {
							t.Errorf("%s has a conflict in %s, which an update writes", p, name)
						}
					}
				default:
					t.Errorf("%s has a conflict, and is neither an archive nor under testdata/hypercase/", p)
				}
			}
			if wantArchive := tt.mainInput != ""; (len(inArchives) > 0) != wantArchive {
				t.Errorf("the archives with a conflict are %v; want a conflict in an archive only where both sides changed the input", inArchives)
			}

			// A person resolves the input, takes main's side of everything an
			// update writes, and runs the update.
			if len(inArchives) > 0 {
				s.git("checkout", "--ours", "--", mergeArchive)
			}
			s.git("checkout", "--theirs", "--", "testdata/hypercase")
			code := tt.mainCode
			s.passes(s.update(code))
			s.commit("merge main")
			s.passes(s.normal(code))
			s.done()
		})
	}
}

// TestUpdateWritesOnlyItsDirectory: an update rewrites no file a person
// edits. After an input changes, the module's update changes only files
// under testdata/hypercase/, and every archive is as the person left it.
func TestUpdateWritesOnlyItsDirectory(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	s.edit(prices, "change an input both packages read", set("in/import/out/quote/A1", "4\n"))
	before := s.snapshot()
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.changesOnlyUnder(before, "the module's update", "testdata/hypercase/")
	s.done()
}

// TestOutputsByteForByte: what an update writes is stored as the code made
// it, byte for byte: a file with no final newline, one with a line shaped
// like an archive's section marker, and one with CRLF line ends. That goes
// for a case's outputs, a file converter's product, and the inputs a
// perturbation makes.
func TestOutputsByteForByte(t *testing.T) {
	t.Parallel()
	t.Run("outputs", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "cant-hold")
		s.write("testdata/script/crlf.txtar", []byte("The output has CRLF line ends.\n-- in/do/crlf/values.txt --\nA1 6\nB1 3\n"), "an output with CRLF line ends")
		s.passes(s.update("echo"))
		dir := harnessDir(".") + "script/"
		s.bytesAre(dir+"no-newline/out/echo/values.txt", "A1 6")
		s.bytesAre(dir+"marker/out/echo/values.txt", "A1 6\n-- x --\n")
		s.bytesAre(dir+"crlf/out/echo/values.txt", "A1 6\r\nB1 3\r\n")
		s.passes(s.normal("echo"))
		s.done()
	})
	t.Run("product", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain")
		s.passes(s.update("chain"))
		s.edit(names, "import makes a file with no final newline", insert("in/import/nonl/quote/x", "x\n", "via/"))
		s.edit(names, "import makes a file with a line shaped like a section marker", insert("in/import/marker/quote/y", "y\n", "via/"))
		s.passes(s.update("chain"))
		dir := harnessDir(".") + "export/names/via/import/quote/"
		s.bytesAre(dir+"x", "x")
		s.bytesAre(dir+"y", "y\n-- x --\n")
		s.passes(s.normal("chain"))
		s.done()
	})
	t.Run("perturbation", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "perturbation-failures")
		only := "-test.run=^TestCorpus$/^script$/^marker$"
		s.passes(s.update("poke", only))
		dir := harnessDir(".") + "script/marker/perturbation/poke/"
		s.bytesAre(dir+"in/do/out/m.txt", "a\n-- x --\n")
		s.bytesAre(dir+"out/echo/m.txt", "a\n-- x --\n")
		s.passes(s.normal("poke", only))
		s.done()
	})
}

// TestHarnessTouchesOnlyItsDirectory: removing a package that registers
// with hypercase, or adding one, changes only its test file and its
// harness directory. In the fixture shared, ./b runs shout over the root
// package's corpus.
func TestHarnessTouchesOnlyItsDirectory(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	pkgs := []childRun{{".", "pkg-a", true}, {"b", "pkg-b", true}}
	s.settle(pkgs...)
	bDir := harnessDir("b")
	test := s.read("b/corpus_test.go")

	before := s.snapshot()
	s.remove("b/corpus_test.go", "remove the package b")
	s.fails(s.normal("pkg-a"), bDir)
	s.removeAll(bDir, "delete its harness directory, as the run says")
	s.passes(s.normal("pkg-a"))
	// The root package's normal run makes the corpus root's lock file, to
	// read b's files in its root-package check, before b is gone.
	s.changesOnlyUnder(before, "removing b", "b/corpus_test.go", bDir, "testdata/.hypercase.lock")

	before = s.snapshot()
	s.write("b/corpus_test.go", test, "add the package b again")
	s.passes(s.run("b", "pkg-b", true))
	s.changesOnlyUnder(before, "adding b, and its update", "b/corpus_test.go", bDir)
	s.passes(s.normal("pkg-a"))
	s.passes(s.run("b", "pkg-b", false))
	s.done()
}

// TestStaleVariantOfOwner: prices drops its hand-written variant doubled,
// whose files of import the root package's harness directory has until
// the root package's update deletes them. ./b reads import's files from
// there, and leaves out those of a variant the archive no longer lists,
// so its update, run before the root package's, runs no case of doubled
// and writes none of its files, and its normal run then runs none either
// and passes. The root package's normal run fails on its stale entry, and
// once its update deletes it, both normal runs pass.
func TestStaleVariantOfOwner(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	s.edit(prices, "drop the variant doubled", func(a *archive.Archive) {
		a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
			m, err := archive.ParseMember(sec.Name)
			return err == nil && m.HandWritten() && strings.HasPrefix(sec.Name, "variant/doubled/")
		})
	})
	r := s.run("b", "strip-b", true)
	s.passes(r)
	s.lacks(r, "variant/doubled")
	s.noneMatch("go/b/export/prices/variant/doubled/", "./b's update should write nothing of a variant the archive no longer lists")
	s.someMatch(topHarness+"/export/prices/variant/doubled/", "only the root package's update deletes its files")
	nb := s.run("b", "strip-b", false)
	s.passes(nb)
	s.lacks(nb, "variant/doubled")
	s.fails(s.normal("strip-a"), harnessDir(".")+"export/prices/variant/doubled/ is left by an update")
	s.passes(s.update("strip-a"))
	s.noneMatch("/variant/doubled/", "the root package's update should have deleted its files of doubled")
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// TestStaleEntries: an update deletes what it wrote that nothing it
// registers or reads would write again: the files of an input whose
// archive is gone, of a test or file converter or perturbation the
// package no longer registers, of a hand-written variant the archive no
// longer lists, of a corpus check the package no longer registers, and of
// a corpus the package registers no type of. A normal run fails on each,
// naming the update. What decides is registration and the archives on
// disk, so an update filtered to no input deletes the same. A file a case
// no longer makes is no such file: the update leaves it, a normal run
// reports it, and strip removes it.
func TestStaleEntries(t *testing.T) {
	t.Parallel()
	a, b := harnessDir("."), harnessDir("b")
	update := "Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to delete it."
	for _, tt := range []struct {
		name, why string
		change    func(s *sandbox) []childRun // makes the change, and returns the module's packages after it
		gone      []string                    // what the update deletes, as parts of paths under testdata/hypercase/
		kept      []string                    // what it keeps
	}{
		{
			name: "archive", why: "the archive plain is deleted",
			change: func(s *sandbox) []childRun { s.remove(plain, "delete an archive"); return stripModule },
			gone:   []string{"/script/plain/"},
			kept:   []string{"/export/prices/"},
		},
		{
			name: "test", why: "./b no longer registers list",
			change: func(s *sandbox) []childRun {
				s.note("b's code drops list")
				return []childRun{{"", "strip-a", true}, {"b", "strip-b-nolist", true}}
			},
			gone: []string{"/out/list/"},
			kept: []string{"/out/evaluate/"},
		},
		{
			name: "owner", why: "list moves from ./b to the root package",
			change: func(s *sandbox) []childRun {
				s.note("list moves from b to the root package")
				return []childRun{{"", "strip-a-list", true}, {"b", "strip-b-nolist", true}}
			},
			gone: []string{"go/b/export/prices/out/list/", "go/b/script/plain/out/list/"},
			kept: []string{"go/b/export/prices/out/evaluate/"},
		},
		{
			name: "perturbation", why: "both packages drop louder from the export type",
			change: func(s *sandbox) []childRun {
				s.note("both packages' code drops louder")
				return []childRun{{"", "strip-a-plain", true}, {"b", "strip-b-plain", true}}
			},
			gone: []string{"/perturbation/louder/"},
			kept: []string{"/export/prices/out/"},
		},
		{
			name: "variant", why: "prices no longer lists the variant doubled",
			change: func(s *sandbox) []childRun {
				s.edit(prices, "drop the variant doubled", func(a *archive.Archive) {
					a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool {
						m, err := archive.ParseMember(sec.Name)
						return err == nil && m.HandWritten() && strings.HasPrefix(sec.Name, "variant/doubled/")
					})
				})
				return stripModule
			},
			gone: []string{"/variant/doubled/"},
			kept: []string{"/variant/more/"},
		},
		{
			name: "check", why: "./b no longer registers the check products",
			change: func(s *sandbox) []childRun {
				s.note("b's code drops the check products")
				return []childRun{{"", "strip-a", true}, {"b", "strip-b-nocheck", true}}
			},
			gone: []string{"go/b/checks/products.txt"},
			kept: []string{"go/" + topHarness + "/checks/cases.txt"},
		},
		{
			name: "left", why: "files a converter, a test, a perturbation and a corpus no longer registered left",
			change: func(s *sandbox) []childRun {
				s.write(a+"export/prices/via/gone/quote/A1", []byte("3\n"), "a dropped file converter's product")
				s.write(b+"export/prices/out/nutrition/outcome", []byte("passed\n"), "a dropped test's outcome")
				s.write(b+"export/prices/variant/doubled/out/nutrition/outcome", []byte("passed\n"), "a dropped test's outcome in a variant")
				s.write(b+"export/prices/perturbation/gone/in/import/out/quote/A1", []byte("3\n"), "a dropped perturbation's input")
				s.write(a+"recipes/soup/out/parse/outcome", []byte("passed\n"), "the outcome of a corpus no type is of")
				return stripModule
			},
			gone: []string{"/via/gone/", "/out/nutrition/", "/perturbation/gone/", "/recipes/"},
			kept: []string{"/export/prices/via/import/"},
		},
	} {
		for _, mode := range []string{"whole", "filtered"} {
			t.Run(tt.name+"/"+mode, func(t *testing.T) {
				t.Parallel()
				s := newSandbox(t, "strip")
				s.note(tt.why)
				s.settle(stripModule...)
				runs := tt.change(s)
				n := s.run(runs[0].pkg, runs[0].registration, false)
				nb := s.run(runs[1].pkg, runs[1].registration, false)
				if n.ok() && nb.ok() {
					t.Errorf("the normal runs pass, and should fail on what is left now that %s", tt.why)
				}
				s.contains(result{out: n.out + nb.out}, update)
				var args []string
				if mode == "filtered" {
					s.note("an update filtered to no input")
					args = []string{"-test.run=^TestCorpus$/^none$"}
				}
				for _, r := range runs {
					s.run(r.pkg, r.registration, true, args...)
				}
				for _, g := range tt.gone {
					s.noneMatch(g, "the update should have deleted it, since "+tt.why)
				}
				for _, k := range tt.kept {
					s.someMatch(k, "the update should have kept it")
				}
				for _, r := range s.settle(runs...) {
					s.passes(r)
				}
				s.done()
			})
		}
	}

	t.Run("unmade", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "strip")
		s.settle(stripModule...)
		old := b + "export/prices/out/list/old.txt"
		s.write(old, []byte("stale\n"), "an output list no longer makes")
		s.run("b", "strip-b", true)
		if !s.exists(old) {
			t.Errorf("the update deleted %s, a file of a case that ran, which it leaves", old)
		}
		s.fails(s.run("b", "strip-b", false), "old.txt")
		s.passes(s.strip())
		if s.exists(old) {
			t.Errorf("strip left %s", old)
		}
		s.done()
	})

	t.Run("form", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "strip")
		s.settle(stripModule...)
		s.edit(prices, "give prices a problem of form", set("bogus", "x\n"))
		for _, r := range stripModule {
			s.run(r.pkg, r.registration, true)
		}
		s.someMatch("go/b/export/prices/out/list/", "an archive with a problem of form still exists, so its files are kept")
		s.done()
	})
}

// TestStaleUnderCorpusRoot: under a corpus root below the module root,
// corp, a normal run's reasons for each stale entry name the corpus and
// the archive by their paths from the module root, where a person finds
// them, and the update deletes the entries.
func TestStaleUnderCorpusRoot(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	a := harnessDir(".")
	s.write("corp/testdata/script/twice.txtar", s.read(twice), "a corpus under the root corp")
	s.write("corp/testdata/script/again.txtar", s.read(twice), "a second archive")
	s.passes(s.update("corp-a"))
	s.remove("corp/testdata/script/again.txtar", "delete the second archive")
	s.write(a+"script/twice/out/gone/outcome", []byte("passed\n"), "a dropped test's outcome")
	s.write(a+"script/twice/perturbation/gone/out/echo/outcome", []byte("passed\n"), "the outcome of a perturbation no corpus type lists")
	s.write(a+"grid/x/out/echo/outcome", []byte("passed\n"), "the outcome of a corpus no type is of")
	update := "\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./... to delete it."
	s.fails(s.normal("corp-a"),
		a+"script/again/ is left by an update, and no update of the package writes it any longer: corp/testdata/script/again.txtar is gone."+update,
		a+"script/twice/out/gone/ is left by an update, and no update of the package writes it any longer: the package owns no test gone over corp/testdata/script/."+update,
		a+"script/twice/perturbation/gone/ is left by an update, and no update of the package writes it any longer: the corpus type of corp/testdata/script/ lists no perturbation gone."+update,
		a+"grid/ is left by an update, and no update of the package writes it any longer: the package registers no corpus type of corp/testdata/grid/."+update)
	s.passes(s.update("corp-a"))
	s.noneMatch("/script/again/", "the update deletes the files of an archive that is gone")
	s.noneMatch("/out/gone/", "the update deletes a dropped test's files")
	s.noneMatch("/perturbation/gone/", "the update deletes the files of a perturbation no corpus type lists")
	s.noneMatch("/grid/", "the update deletes the files of a corpus no type is of")
	s.passes(s.normal("corp-a"))
	s.done()
}

// TestDiffSeparatesInputs: after a person changes an input and runs the
// update, the archive's diff is the input's change alone, everything else
// that changed is under testdata/hypercase/, and the one line of
// .gitattributes marks all of that as generated.
func TestDiffSeparatesInputs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.write(".gitattributes", []byte(attributes), "what the repository says of its files")
	s.settle(stripModule...)
	s.commit("the base")
	s.edit(prices, "change an input both packages read", set("in/import/out/quote/A1", "4\n"))
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.commit("the change")
	for _, p := range strings.Fields(s.git("diff", "--name-only", "HEAD~1", "HEAD")) {
		if p != prices && !strings.HasPrefix(p, "testdata/hypercase/") {
			t.Errorf("%s changed, and is neither the archive changed nor under testdata/hypercase/", p)
		}
	}
	diffHas(t, s.git("diff", "-U0", "HEAD~1", "HEAD", "--", prices), []string{"4"}, []string{"3"})
	written := s.filesUnder(harnessDir("."))
	if len(written) == 0 {
		t.Fatal("the update wrote nothing under " + harnessDir("."))
	}
	got := s.git("check-attr", "linguist-generated", "text", "--", written[0])
	want := written[0] + ": linguist-generated: set\n" + written[0] + ": text: unset\n"
	if got != want {
		t.Errorf("git check-attr says:\n%s\nwant:\n%s", got, want)
	}
	s.done()
}

// TestNoSharedFiles: no two updates write one file. Each of the fixture
// strip's packages, running its inputs at once, changes only files under
// its own harness directory, and none the other does; the two run at once,
// and then again until a pass changes nothing, leave the files each alone
// leaves. The passes after the first are there because b's check reads
// a's files: run at once with a, it can find them as they were before a's
// update wrote them.
func TestNoSharedFiles(t *testing.T) {
	t.Parallel()
	a, b := childRun{".", "strip-a-concurrent", true}, childRun{"b", "strip-b-concurrent", true}
	start := func(s *sandbox) {
		s.settleQuiet(a, b)
		s.edit(prices, "change an input both packages read", set("in/import/out/quote/A1", "4\n"))
		s.edit(plain, "change an input b reads", set("in/evaluate/out/values.txt", "a1 2\n"))
	}
	alone := newSandbox(t, "strip")
	start(alone)
	before := alone.snapshot()
	alone.quiet(a)
	changedA := alone.changesOnlyUnder(before, "the root package's update", harnessDir("."))
	before = alone.snapshot()
	alone.quiet(b)
	changedB := alone.changesOnlyUnder(before, "b's update", harnessDir("b"))
	for _, p := range changedA {
		if slices.Contains(changedB, p) {
			t.Errorf("both packages' updates wrote %s", p)
		}
	}
	for pass := 1; ; pass++ {
		before := alone.snapshot()
		alone.quiet(a)
		alone.quiet(b)
		if maps.EqualFunc(before, alone.snapshot(), bytes.Equal) {
			break
		}
		if pass == 5 {
			t.Fatalf("the updates one after the other still change files after %d passes", pass)
		}
	}
	want := alone.snapshot()

	s := newSandbox(t, "strip")
	start(s)
	for i, r := range s.execParallel(a, b) {
		if !r.ok() {
			t.Errorf("%s's update failed:\n%s", []childRun{a, b}[i].pkg, r.out)
		}
	}
	s.note("the two packages' updates, run at once")
	s.settleQuiet(a, b)
	got := s.snapshot()
	for _, p := range slices.Sorted(maps.Keys(want)) {
		if !bytes.Equal(got[p], want[p]) {
			t.Errorf("%s differs between the packages' updates run at once and one after the other", p)
		}
	}
	for p := range got {
		if _, ok := want[p]; !ok {
			t.Errorf("%s is left by the packages' updates run at once, and not by each alone", p)
		}
	}
	s.done()
}

// TestHarnessLock: a run takes the corpus root's lock shared to read
// another package's harness directory, and an update takes it
// exclusively to write in its own, so neither comes between the other's
// files. While the test has the lock exclusively, b's normal run, which
// reads the root package's files of import, waits for it; while the test
// has it shared, the root package's update, which has files to write,
// waits for it. A wait is shown by a run that hasn't exited after a
// pause: a run that waits passes, however long the pause, and one that
// took no lock fails, unless it took longer than the pause.
func TestHarnessLock(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	lock := s.path("testdata/" + archive.LockFile)
	waits := func(what, how string, take func(string) (func(), error), c childRun) {
		t.Helper()
		release, err := take(lock)
		if err != nil {
			t.Fatal(err)
		}
		s.note("the test takes the lock " + how)
		done := make(chan result, 1)
		go func() { done <- s.exec(c.pkg, c.registration, c.env()) }()
		select {
		case r := <-done:
			release()
			t.Errorf("%s ran to its end while the test had the lock %s:\n%s", what, how, r.out)
			return
		case <-time.After(time.Second):
		}
		s.note("a second later, " + what + " is still running; the test releases the lock")
		release()
		if r := <-done; !r.ok() {
			t.Errorf("%s failed once the test released the lock:\n%s", what, r.out)
		}
	}
	waits("b's normal run", "exclusively", rootlock.Exclusive, childRun{"b", "strip-b", false})
	s.edit(prices, "change an input whose files the root package's update writes", set("in/import/out/quote/A1", "4\n"))
	waits("the root package's update", "shared", rootlock.Shared, childRun{".", "strip-a", true})
	if got := string(s.read(harnessDir(".") + "export/prices/via/import/quote/A1")); got != "4\n" {
		t.Errorf("the root package's update wrote import's product quote/A1 as %q, not %q", got, "4\n")
	}
	s.done()
}

// TestHarnessLockReadOnly: a run that reads another package's harness
// directory makes the corpus root's lock where it is missing, to take it
// shared. A checkout has no lock, since git ignores it, so where testdata/
// can't be written, b's normal run, which reads the root package's files
// of import, fails, saying it can't take the lock, and changes nothing.
// Once a run has made the lock, it is there whether testdata/ can be
// written or not, and b's normal run takes it and passes.
func TestHarnessLockReadOnly(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	lock := "testdata/" + archive.LockFile
	if s.exists(lock) {
		s.remove(lock, "the lock, which a checkout has not, since git ignores it")
	}
	testdata := s.path("testdata")
	writable := func(ok bool) {
		t.Helper()
		mode, says := os.FileMode(0o555), "testdata/ can't be written"
		if ok {
			mode, says = 0o755, "testdata/ can be written"
		}
		if err := os.Chmod(testdata, mode); err != nil {
			t.Fatal(err)
		}
		s.note(says)
	}
	t.Cleanup(func() { os.Chmod(testdata, 0o755) })
	writable(false)
	if f, err := os.CreateTemp(testdata, "probe"); err == nil {
		f.Close()
		os.Remove(f.Name())
		t.Skip("a directory with no write permission can still be written here")
	}
	before := s.snapshot()
	s.fails(s.run("b", "strip-b", false), "taking the lock of the module-root corpus: ", "permission denied")
	s.unchanged(before)
	writable(true)
	s.passes(s.run("b", "strip-b", false))
	if !s.exists(lock) {
		t.Errorf("b's normal run made no lock at %s", lock)
	}
	writable(false)
	s.passes(s.run("b", "strip-b", false))
	writable(true)
	s.done()
}

// plain is the fixture strip's script archive.
const plain = "testdata/script/plain.txtar"

// quiet runs one child, and records only that it ran and how it exited:
// the output of a package that runs its inputs at once is in no fixed
// order.
func (s *sandbox) quiet(c childRun) {
	s.t.Helper()
	r := s.exec(c.pkg, c.registration, c.env())
	if !r.ok() {
		s.t.Errorf("the run of %s failed:\n%s", c.registration, r.out)
	}
	fmt.Fprintf(&s.transcript, "$ %s  # %s, its output in no fixed order\n", strings.Join(append(c.env(), "go test ./"+c.pkg), " "), c.registration)
}

// settleQuiet runs the update as settle does, and records only that it
// ran.
func (s *sandbox) settleQuiet(runs ...childRun) {
	s.t.Helper()
	for pass := 1; ; pass++ {
		before := s.snapshot()
		s.execParallel(runs...)
		if maps.EqualFunc(before, s.snapshot(), bytes.Equal) {
			s.note("the update, run until a pass changes nothing")
			return
		}
		if pass == 5 {
			s.t.Fatalf("the update still changes files after %d passes", pass)
		}
	}
}
