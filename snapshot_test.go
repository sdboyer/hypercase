package hypercase_test

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/hooks"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/tempwrite"
	"github.com/sdboyer/hypercase/root"
	"github.com/sdboyer/hypercase/snapshot"
)

// The snapshot primitives, with the runner: what Create writes is an input
// the runner reads as any other.
//
// Create and RewriteInputs refuse while the fixtures' update variable is
// set, and these tests call them in this process, so each clears the
// variable with t.Setenv, and none runs in parallel. Create writes only
// under a corpus root a registry records, so each test's first update
// writes the package's registry before it creates an input.

// moduleCorpus returns the sandbox's module-root corpus.
func (s *sandbox) moduleCorpus() root.Corpus {
	s.t.Helper()
	c, err := root.Find(s.dir, ".")
	if err != nil {
		s.t.Fatal(err)
	}
	return c
}

// create writes an input into the sandbox's module-root corpus with
// snapshot.Create, as a project's command would, and notes it.
func (s *sandbox) create(name string, trees map[string]fs.FS) string {
	s.t.Helper()
	return s.createAt(s.moduleCorpus(), name, trees)
}

// createAt writes an input under a corpus root of the sandbox with
// snapshot.Create, and notes it.
func (s *sandbox) createAt(corpus root.Corpus, name string, trees map[string]fs.FS) string {
	s.t.Helper()
	path, err := snapshot.Create(corpus, project, scriptFormat, name, s.serialize(trees))
	if err != nil {
		s.t.Fatal(err)
	}
	rel, _ := filepath.Rel(s.dir, path)
	rel = filepath.ToSlash(rel)
	s.note("snapshot.Create wrote %s", rel)
	s.cat(rel)
	return rel
}

func (s *sandbox) serialize(trees map[string]fs.FS) []archive.Section {
	s.t.Helper()
	ss, err := snapshot.Serialize(trees)
	if err != nil {
		s.t.Fatal(err)
	}
	return ss
}

// registers runs the first update of a registration of the module's
// root package over a corpus root, which writes the package's registry at
// the top of the repository, the module root, and notes it. With no input
// yet, the update fails on each suite, which applies to no input, and
// writes the registry still.
func (s *sandbox) registers(registration string) {
	s.t.Helper()
	s.note("the first update writes the package's registry, which names the corpus root Create writes under, and fails, since no suite has an input yet")
	s.fails(s.update(registration), "applies to no input: its corpus, ")
	if !s.exists(registry.PathOf(lang.Go, introot.TopDir())) {
		s.t.Fatal("the first update wrote no registry")
	}
}

// TestSnapshotFlaws: an input that Create wrote from a script whose
// resolve/ tree makes resolve err, as a sheet with a cycle does, states
// no flaw. resolve's test finds an error on an input that states none of
// the flaws it reads, so the hypercase fails, and the update writes
// nothing for it. Once a person adds a flaws section stating
// circular, the update writes the hypercase, and it passes.
func TestSnapshotFlaws(t *testing.T) {
	t.Setenv(fixtureUpdate, "")
	s := newSandbox(t, "empty")
	s.registers("ladder")
	rel := s.create("cycle", map[string]fs.FS{"resolve": fstest.MapFS{"error": {Data: []byte("A1 -> B1 -> A1: cycle\n")}}})
	failed := "resolve failed:\n  an error, and the input states none of circular, dangling: A1 -> B1 -> A1: cycle\nFix the code or the test. An update writes nothing for this hypercase."
	s.fails(s.update("ladder"), failed)
	s.catInput(rel)
	if _, ok := s.merged(rel).Section("out/resolve/go/outcome"); ok {
		t.Errorf("the update wrote resolve's outcome, for a hypercase whose test fails:\n%s", s.read(rel))
	}
	s.edit(rel, "a person describes the input", func(a *archive.Archive) {
		a.Comment = []byte("resolve meets a cycle.\n")
	})
	s.fails(s.normal("ladder"), failed, "--- FAIL: TestCorpus/script/cycle/resolve")
	s.edit(rel, "a person states circular", insert("flaws", "circular\n", "out/"))
	s.passes(s.update("ladder"))
	s.hasSections(rel, map[string]string{"out/resolve/go/error.txt": "A1 -> B1 -> A1: cycle\n"})
	r := s.normal("ladder")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/script/cycle/resolve")
	s.done()
}

// TestSnapshotDescription: an input that Create wrote has an empty comment.
// An update writes its outputs, and the root-package check fails on it,
// naming the missing description.
func TestSnapshotDescription(t *testing.T) {
	t.Setenv(fixtureUpdate, "")
	s := newSandbox(t, "empty")
	s.registers("ladder")
	rel := s.create("six", map[string]fs.FS{"calc": fstest.MapFS{"out/values.txt": {Data: []byte("6\n")}}})
	s.passes(s.update("ladder"))
	s.catInput(rel)
	s.hasSections(rel, map[string]string{"out/calc/go/values.txt": "6\n"})
	s.fails(s.normal("ladder"), rel+": the archive has no description: its comment, the text before the first section, is empty\nWrite the input's description, in prose, as the archive's comment, the text before its first section.")
	s.done()
}

// TestSnapshotRewriteAfterUpdate: a command loads an input that Create
// wrote, an update in another process writes the hypercase's outputs, then the
// command's RewriteInputs runs: the update's files survive, in the harness
// directory, beside the replaced input, and the next normal run compares
// the output against them.
func TestSnapshotRewriteAfterUpdate(t *testing.T) {
	t.Setenv(fixtureUpdate, "")
	s := newSandbox(t, "empty")
	s.registers("ladder")
	rel := s.create("six", map[string]fs.FS{"calc": fstest.MapFS{"out/values.txt": {Data: []byte("6\n")}}})
	s.edit(rel, "a person describes the input", func(a *archive.Archive) {
		a.Comment = []byte("calc gives 6.\n")
	})
	if _, err := snapshot.Load(scriptFormat, s.path(rel)); err != nil {
		t.Fatal(err)
	}
	s.note("snapshot.Load read %s", rel)
	s.passes(s.update("ladder"))
	err := snapshot.RewriteInputs(s.moduleCorpus(), project, s.path(rel), "", []archive.Section{{Name: "in/calc/out/values.txt", Data: []byte("7\n")}})
	if err != nil {
		t.Fatal(err)
	}
	s.note("snapshot.RewriteInputs replaced in/calc/out/values.txt in %s", rel)
	s.catInput(rel)
	s.hasSections(rel, map[string]string{"in/calc/out/values.txt": "7\n", "out/calc/go/values.txt": "6\n"})
	s.fails(s.normal("ladder"), "out/calc/values.txt differs")
	s.done()
}

// TestSnapshotCorpusRoot: a command finds the corpus root with
// root.Find, from its own directory, and Create under that root writes
// where a run reads: the module root, for a package that passes no
// hypercase.Root, and corp under it, for one that passes
// hypercase.Root("corp"). Create under the other root, which the
// package's registry doesn't record, is refused, and writes nothing.
func TestSnapshotCorpusRoot(t *testing.T) {
	t.Setenv(fixtureUpdate, "")
	for _, c := range []struct {
		name, rel, other, registration, test string
		trees                                map[string]fs.FS
		out                                  map[string]string
	}{
		{"module", ".", "corp", "ladder", "calc", map[string]fs.FS{"calc": fstest.MapFS{"out/values.txt": {Data: []byte("6\n")}}}, map[string]string{"out/calc/go/values.txt": "6\n"}},
		{"corp", "corp", ".", "corp-a", "echo", map[string]fs.FS{"do": fstest.MapFS{"out/values.txt": {Data: []byte("A1 6\n")}}}, map[string]string{"out/echo/go/values.txt": "A1 6\n"}},
	} {
		t.Run(c.name, func(t *testing.T) {
			s := newSandbox(t, "empty")
			cmd := s.path("cmd/snapshot")
			for _, d := range []string{cmd, s.path(c.rel), s.path(c.other)} {
				if err := os.MkdirAll(d, 0o755); err != nil {
					t.Fatal(err)
				}
			}
			s.registers(c.registration)
			other, err := root.Find(cmd, c.other)
			if err != nil {
				t.Fatal(err)
			}
			before := s.snapshot()
			_, err = snapshot.Create(other, project, scriptFormat, "six", s.serialize(c.trees))
			if err == nil {
				t.Fatalf("Create wrote under %s, which no registry records", c.other)
			}
			s.note("snapshot.Create under the corpus root %s, which the registry doesn't record, is refused:\n%s", c.other, strings.TrimSuffix(s.normalize([]byte(err.Error())), "\n"))
			s.unchanged(before)
			corpus, err := root.Find(cmd, c.rel)
			if err != nil {
				t.Fatal(err)
			}
			s.note("root.Find, from cmd/snapshot, found the corpus root %s", filepath.ToSlash(mustRel(t, s.dir, corpus.Dir())))
			rel := s.createAt(corpus, "six", c.trees)
			s.edit(rel, "a person describes the input", func(a *archive.Archive) {
				a.Comment = []byte("The script gives 6.\n")
			})
			u := s.update(c.registration)
			s.passes(u)
			s.contains(u, "--- PASS: TestCorpus/script/six/"+c.test)
			s.catInput(rel)
			s.hasSections(rel, c.out)
			s.passes(s.normal(c.registration))
			s.done()
		})
	}
}

// TestSnapshotFailedCreate: a Create that fails once its temp file is
// written keeps the directory it made, corp/testdata/script/, and a normal
// run reads the empty corpus directory as it read the missing one: its
// output is the same.
func TestSnapshotFailedCreate(t *testing.T) {
	t.Setenv(fixtureUpdate, "")
	s := newSandbox(t, "empty")
	cmd := s.path("cmd/snapshot")
	for _, d := range []string{cmd, s.path("corp")} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	s.registers("corp-a")
	if s.exists("corp/testdata/script") {
		t.Fatal("corp/testdata/script/ exists before any Create")
	}
	s.note("a normal run, with no corp/testdata/script/")
	missing := s.normal("corp-a")
	corpus, err := root.Find(cmd, "corp")
	if err != nil {
		t.Fatal(err)
	}
	hooks.AfterTemp = func(string) error { return errors.New("the disk is full") }
	_, err = snapshot.Create(corpus, project, scriptFormat, "six", s.serialize(map[string]fs.FS{"do": fstest.MapFS{"out/values.txt": {Data: []byte("A1 6\n")}}}))
	hooks.AfterTemp = nil
	if err == nil {
		t.Fatal("Create succeeded, and its write should fail")
	}
	s.note("snapshot.Create fails:\n%s", strings.TrimSuffix(s.normalize([]byte(err.Error())), "\n"))
	entries, err := os.ReadDir(s.path("corp/testdata/script"))
	if err != nil || len(entries) > 0 {
		t.Fatalf("the failed Create left corp/testdata/script/ holding %v (%v), not empty", entries, err)
	}
	s.note("the failed Create keeps corp/testdata/script/, empty; a normal run")
	empty := s.normal("corp-a")
	if empty != missing {
		t.Errorf("a run reads an empty corpus directory otherwise than a missing one:\n%s\nnot:\n%s", empty.out, missing.out)
	}
	s.done()
}

// TestSnapshotUntestedRegistry: a package, b, that registers a format
// and a morphism over it, and no suite, passes its first update with no
// input yet, and the update writes its registry, so Create then writes an
// input into the type's directory, testdata/grid/. Once b holds no _test.go
// file, Create refuses b's registry, and writes nothing, and so does the
// run, before the root-package check, which would fail on the archive in
// testdata/grid/, as it does once b's harness directory, with its registry,
// is gone.
func TestSnapshotUntestedRegistry(t *testing.T) {
	t.Setenv(fixtureUpdate, "")
	s := newSandbox(t, "empty")
	s.registers("ladder")
	s.write("b/corpus_test.go", []byte(packageTestFile), "give b its tests")
	s.passes(s.run("b", "grid-morphism", true))
	if !s.exists("testdata/hypercase/go/b/registry.json") {
		t.Fatal("b's first update wrote no registry")
	}
	trees := map[string]fs.FS{"cells": fstest.MapFS{"A1": {Data: []byte("6\n")}}}
	path, err := snapshot.Create(s.moduleCorpus(), project, gridFormat, "six", s.serialize(trees))
	if err != nil {
		t.Fatal(err)
	}
	rel, _ := filepath.Rel(s.dir, path)
	rel = filepath.ToSlash(rel)
	s.note("snapshot.Create wrote %s", rel)
	s.edit(rel, "a person describes the input", func(a *archive.Archive) {
		a.Comment = []byte("A grid of one cell.\n")
	})
	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	before := s.snapshot()
	_, err = snapshot.Create(s.moduleCorpus(), project, gridFormat, "seven", s.serialize(trees))
	if err == nil {
		t.Fatal("Create wrote, beside a registry in a package with no _test.go file")
	}
	s.note("snapshot.Create into testdata/grid/ is refused:\n%s", strings.TrimSuffix(s.normalize([]byte(err.Error())), "\n"))
	s.unchanged(before)
	undeclared := "testdata/grid/ holds archives, and no registry declares the directory"
	r := s.normal("ladder")
	s.fails(r, untestedRefusal("testdata/hypercase/go/b/registry.json"))
	s.lacks(r, undeclared)
	s.removeAll(harnessDir("b"), "delete b's harness directory, with its registry")
	s.fails(s.normal("ladder"), undeclared)
	s.done()
}

// mustRel returns target relative to base, which holds it, failing the
// test if it doesn't.
func mustRel(t *testing.T, base, target string) string {
	t.Helper()
	b, err := filepath.EvalSymlinks(base)
	if err != nil {
		t.Fatal(err)
	}
	tg, err := filepath.EvalSymlinks(target)
	if err != nil {
		t.Fatal(err)
	}
	r, err := filepath.Rel(b, tg)
	if err != nil {
		t.Fatal(err)
	}
	return r
}

// TestReadMergedRefusesAsTheRun: snapshot.ReadMerged is no package's run,
// so it repeats the run's message on each kind of registry, and of entry
// of the archive's corpus, the run refuses: for each, from one fixture,
// the normal run over the module-root corpus fails with the message
// ReadMerged gives, whole, from the start of a line to the end of one. The
// kinds: a registry with git's conflict markers, one whose package has no
// tests, a temp file among the registries, a registry named by a symbolic
// link's path, one of a package in a repository nested in the corpus
// root's, one whose corpus root goes through a symbolic link, a harness
// directory with no registry, a registry.json that is no registry, another
// file among the registries no update writes, another package's registry
// from a later hypercase, an archive that is a symbolic link, a corpus's
// directory that is one, and a directory among the corpus's archives.
func TestReadMergedRefusesAsTheRun(t *testing.T) {
	t.Parallel()
	registryOf := func(corpusRoot string) []byte {
		return fmt.Appendf(nil, `{"version": %d, "corpusRoot": %q, "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Version, corpusRoot)
	}
	link := func(s *sandbox, target, name string) {
		s.t.Helper()
		if err := os.Symlink(target, s.path(name)); err != nil {
			s.t.Fatal(err)
		}
		s.note("%s is a symbolic link to %s", name, target)
	}
	for _, tt := range []struct {
		name  string
		setup func(s *sandbox)
		kind  string // what the message says of this kind alone
	}{
		{"conflict markers", func(s *sandbox) {
			s.write("b/corpus_test.go", []byte(packageTestFile), "a package with tests")
			s.write("testdata/hypercase/go/b/registry.json", append([]byte("<<<<<<< HEAD\n=======\n>>>>>>> main\n"), registryOf(".")...), "b's registry, with git's conflict markers")
		}, "has git's conflict markers at byte 0."},
		{"untested", func(s *sandbox) {
			s.write("testdata/hypercase/go/gone/registry.json", registryOf("."), "a registry whose package has no tests")
		}, "or restore its package's tests."},
		// A read while an update writes its registry finds the update's
		// temp file, and fails with this message: hypercase#310.
		{"temp file", func(s *sandbox) {
			s.write("testdata/hypercase/go/"+tempwrite.Prefix+"x-1", []byte("x\n"), "a temp file among the registries")
		}, "testdata/hypercase/go/" + tempwrite.Prefix + "x-1 is a temp file left by a write that was cut short.\nDelete it."},
		{"linked package", func(s *sandbox) {
			s.write("real/corpus_test.go", []byte(packageTestFile), "a package with tests")
			link(s, "real", "link")
			s.write("testdata/hypercase/go/link/registry.json", registryOf("."), "a registry named by the link's path")
		}, "and run its package's tests by the package's real path."},
		{"nested repository", func(s *sandbox) {
			s.write("sub/.git", []byte("gitdir: ../.git/modules/sub\n"), "a git repository at sub, nested in the fixture's")
			s.write("sub/pkg/corpus_test.go", []byte(packageTestFile), "a package with tests, in sub")
			s.write("testdata/hypercase/go/sub~pkg/registry.json", registryOf("."), "a registry of the package in sub")
		}, "a corpus root in the package's repository."},
		{"linked corpus root", func(s *sandbox) {
			s.write("real/README", []byte("The corpus root real.\n"), "the directory real")
			link(s, "real", "other")
			s.write("p/corpus_test.go", []byte(packageTestFile), "a package with tests")
			s.write("testdata/hypercase/go/p/registry.json", registryOf("other"), "a registry that names the link's path as its corpus root")
		}, "the corpus root's real path, a directory of the package's repository."},
		{"no registry", func(s *sandbox) {
			s.write("testdata/hypercase/go/b/notes", []byte("x\n"), "a harness directory with no registry")
		}, "Delete it, or run the update that writes its registry.json."},
		{"no registry's head", func(s *sandbox) {
			s.write("b/corpus_test.go", []byte(packageTestFile), "a package with tests")
			s.write("testdata/hypercase/go/b/registry.json", []byte("{}\n"), "a registry.json with no version")
		}, "Fix the file, or delete its harness directory, testdata/hypercase/go/b/."},
		{"no registry's file", func(s *sandbox) {
			s.write("testdata/hypercase/go/README", []byte("x\n"), "a file among the registries")
		}, "Fix the file, or delete it."},
		{"later version", func(s *sandbox) {
			s.write("b/corpus_test.go", []byte(packageTestFile), "a package with tests")
			s.write("testdata/hypercase/go/b/registry.json", fmt.Appendf(nil, "{\n  \"version\": %d\n}\n", registry.Version+1), "a registry from a later hypercase")
		}, "Run the update of the go package in b to write it."},
		{"linked archive", func(s *sandbox) {
			if err := os.Rename(s.path("testdata/script/twice.txtar"), s.path("twice.real")); err != nil {
				s.t.Fatal(err)
			}
			link(s, "../../twice.real", "testdata/script/twice.txtar")
		}, "testdata/ holds no symbolic links: testdata/script/twice.txtar is one."},
		{"linked corpus directory", func(s *sandbox) {
			if err := os.Rename(s.path("testdata/script"), s.path("script.real")); err != nil {
				s.t.Fatal(err)
			}
			link(s, "../script.real", "testdata/script")
		}, "testdata/ holds no symbolic links: testdata/script is one."},
		{"no archive's entry", func(s *sandbox) {
			s.write("testdata/script/extra.txtar/README", []byte("x\n"), "a directory among the corpus's archives")
		}, "testdata/script/extra.txtar is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory."},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			s := newSandbox(t, "basic")
			tt.setup(s)
			_, err := snapshot.ReadMerged(s.moduleCorpus(), s.path("testdata/script/twice.txtar"))
			if err == nil || !strings.Contains(err.Error(), tt.kind) {
				t.Fatalf("ReadMerged gives %v, and the message of this kind says %q", err, tt.kind)
			}
			r := s.normal("echo")
			if !strings.Contains("\n"+flat(r.out), "\n"+flat(err.Error())+"\n") {
				t.Errorf("the run's output doesn't give ReadMerged's message whole:\n%v\nThe run's output:\n%s", err, r.out)
			}
		})
	}
}

// TestRunNoDirectory records the message of a normal run where the corpus
// root's testdata/, or the directory of a corpus its package reads, is a
// regular file: the error alone, which names the directory on disk, or by
// its path from the corpus root. What is right is a message of its own, as
// snapshot.ReadMerged gives: hypercase#323.
func TestRunNoDirectory(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct{ name, path, want string }{
		{"the corpus root's testdata", "corp/testdata", "reading corp/testdata/script: lstat $SANDBOX/corp/testdata/script: not a directory"},
		{"the corpus's directory", "corp/testdata/script", "reading corp/testdata/script: open testdata/script: not a directory"},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			s := newSandbox(t, "shared")
			s.write("corp/testdata/script/twice.txtar", s.read(twice), "a corpus under the root corp")
			s.passes(s.update("corp-a"))
			if err := os.RemoveAll(s.path(tt.path)); err != nil {
				t.Fatal(err)
			}
			s.write(tt.path, []byte("x\n"), "a regular file where a directory belongs")
			s.fails(s.normal("corp-a"), tt.want)
		})
	}
}
