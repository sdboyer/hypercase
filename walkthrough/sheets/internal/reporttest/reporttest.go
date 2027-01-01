// Package reporttest runs hypercase report over a change to a corpus root of
// the sheets toy, as a person does on a branch, for the steps whose report
// tests show the report's goldens. It also runs a corpus root's tests on a
// change they fail on, for the steps that show what a failing run reports.
package reporttest

import (
	"bytes"
	"errors"
	"flag"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// A Step is a corpus root of the toy, and the change its report test
// reports on.
type Step struct {
	// Dir is the corpus root, by slash path from the module root. The
	// test runs in it.
	Dir string
	// UpdateVar is the project's update variable.
	UpdateVar string
	// Read is what the report reads, as pathspecs from the module root:
	// everything the scratch commits contain, but for go.mod, which every
	// commit contains.
	Read []string
	// Packages is the go test pattern of the packages whose update writes
	// the corpus root, from the module root. Updates of them write it all.
	Packages string
	// Updates is how many updates of Packages write the corpus root, one
	// when it is 0. The update runs the packages at once, so a corpus
	// check or a hypothesis that reads another package's hypercases can read
	// them before that package writes them, and its findings take a
	// second update to settle.
	Updates int
	// Prepare, if set, changes the scratch module before main's update.
	Prepare func(t *testing.T, repo string)
	// Change is the branch's change.
	Change []Edit
}

// keep names a directory for Report to make its scratch repository in, and
// to leave there when the test ends, for a tool that reads the two
// revisions after it: the tutorial's site shows step 9's view of them. It
// is a flag of each test binary that imports the package:
//
//	go test -run '^TestReport$' ./tutorial/step09 -args -reporttest.keep=<dir>
//
// The path is absolute, and names a directory that doesn't exist, in one
// that does, so that one Report keeps its repository there, and a second
// fails.
var keep = flag.String("reporttest.keep", "", "make the report's scratch repository in `dir`, which must not exist, and leave it there")

// An Edit is one change to a file of the scratch module, by slash path from
// its root: the file, or a directory and everything below it, deleted
// where Delete says so, the file renamed to To, or else Old replaced by
// New, once. A path may be a member of a packed file in a harness
// directory, by its location, as subtree.SplitMember splits it, which is
// deleted, or has Old replaced, as a file is.
type Edit struct {
	Path     string
	Delete   bool
	To       string
	Old, New string
}

// Report runs the report. In a scratch repository, it runs s.Updates
// updates on the toy as it is on main and commits it, makes the change on
// the branch change, runs the updates there, commits again, and reports
// from the merge base to HEAD, in the corpus root. The ranked changes, as
// plain text, are testdata/report.txt, and the page is
// testdata/report.html. The update rewrites both. The scratch repository
// is the test's temp dir, or the one -reporttest.keep names, which the
// test leaves behind.
//
// The scratch repository's commits contain what the report reads, and
// nothing else: go.mod, which places the module root, and s.Read. The Go
// source the update builds is in its working tree, out of the commits, so
// the page's commits move only when what the report reads does.
//
// The toy is copied from this module's working tree, which, in the module's
// update, another package can be writing while the test copies it. Each
// file is copied as it was before such a write or after it, and the updates
// before each commit rewrite what the toy's code writes, so each revision
// contains what the code writes for it either way.
func (s Step) Report(t *testing.T) {
	update := s.updating(t)
	hypercase := s.buildHypercase(t)
	repo, err := scratchRepo(*keep, t.TempDir)
	if err != nil {
		t.Fatal(err)
	}
	modfile := s.scratch(t, repo)
	if s.Prepare != nil {
		s.Prepare(t, repo)
	}
	s.runUpdate(t, repo, modfile)
	s.commit(t, repo, "main")

	git(t, repo, "switch", "-q", "-c", "change")
	for _, e := range s.Change {
		e.apply(t, repo)
	}
	s.runUpdate(t, repo, modfile)
	s.commit(t, repo, "change")

	base := strings.TrimSpace(git(t, repo, "merge-base", "main", "HEAD"))
	dir := filepath.Join(repo, filepath.FromSlash(s.Dir))
	s.golden(t, update, "testdata/report.txt", report(t, hypercase, dir, "--format", "text", base, "HEAD"))
	s.golden(t, update, "testdata/report.html", report(t, hypercase, dir, base, "HEAD"))
}

// Fails records what the corpus root's tests report when a change makes
// them fail. It copies the toy into a scratch directory and brings the
// copy's outputs up to date with s.Updates updates. It then applies the
// change and runs s.Packages twice: first as a normal run, then as an
// update. Both runs must fail. The messages each run logs, as notes
// returns them, are compared with a golden file: run for the normal run,
// and update for the update, both by path from the corpus root. The
// module's own update rewrites both goldens.
func (s Step) Fails(t *testing.T, run, update string, change []Edit) {
	updating := s.updating(t)
	repo := t.TempDir()
	modfile := s.scratch(t, repo)
	s.runUpdate(t, repo, modfile)
	for _, e := range change {
		e.apply(t, repo)
	}
	for _, r := range []struct{ what, name, updateVar string }{
		{"the normal run", run, ""},
		{"the update", update, s.UpdateVar + "=1"},
	} {
		cmd := exec.Command("go", "test", "-modfile="+modfile, "-trimpath", "-count=1", "-run=^TestCorpus$", s.Packages)
		cmd.Dir = repo
		cmd.Env = s.goEnv(r.updateVar)
		out, err := cmd.CombinedOutput()
		got := notes(out)
		if err == nil || len(got) == 0 {
			t.Fatalf("%s on the change: %v, and it reports %d bytes of notes; want one that fails, and reports why\n%s", r.what, err, len(got), out)
		}
		if updating {
			if err := os.WriteFile(r.name, got, 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(r.name)
		if err != nil {
			t.Fatalf("%v\nRun %s=1 go test -count=1 ./... in walkthrough/sheets to write it, and read it.", err, s.UpdateVar)
		}
		if !bytes.Equal(got, want) {
			n, g, w := firstDiff(got, want)
			t.Errorf("%s differs from what %s reports, first at line %d:\n\trun: %s\n\tgolden: %s\nIf the change is intended, run %s=1 go test -count=1 ./... in walkthrough/sheets and read the diff.", r.name, r.what, n, g, w, s.UpdateVar)
		}
	}
}

// logged matches the first line of a message a test logged, as go test
// prints it: indented under its test, after the file and line that logged
// it.
var logged = regexp.MustCompile(`^( *)[^ :]+\.go:[0-9]+: (.*)$`)

// notes returns the messages the tests of a go test run logged, from what
// the run printed: each message's first line, without its indent and the
// file and line that logged it, then its further lines, which go test
// indents four spaces under the first, indented four spaces, but for an
// empty one, which go test prints as the indent alone and notes as an
// empty line. It leaves out the rest: each test's result line, which has
// its duration, and the package's.
func notes(out []byte) []byte {
	var b bytes.Buffer
	under := -1 // the indent of a message's further lines, or -1 outside a message
	for line := range strings.Lines(string(out)) {
		line = strings.TrimSuffix(line, "\n")
		if m := logged.FindStringSubmatch(line); m != nil {
			under = len(m[1]) + 4
			b.WriteString(m[2] + "\n")
			continue
		}
		switch {
		case under >= 0 && len(line) == under && strings.TrimSpace(line) == "":
			b.WriteString("\n")
			continue
		case under >= 0 && len(line) > under && strings.TrimSpace(line[:under]) == "":
			b.WriteString("    " + line[under:] + "\n")
			continue
		}
		under = -1
	}
	return b.Bytes()
}

// scratchRepo returns the directory Report makes its scratch repository in:
// keep, made new, where it is set, or else a new directory temp returns.
// WriteMember writes data as the member of a packed file at p, a member's
// location from the scratch module's root, as subtree.SplitMember splits
// it, as a run before can leave a member.
func WriteMember(t *testing.T, repo, p string, data []byte) {
	t.Helper()
	file, name, ok := subtree.SplitMember(p)
	if !ok {
		t.Fatalf("%s is no member's location", p)
	}
	if err := subtree.Rewrite(filepath.Join(repo, filepath.FromSlash(file)), func(m map[string][]byte) { m[name] = data }); err != nil {
		t.Fatal(err)
	}
}

func scratchRepo(keep string, temp func() string) (string, error) {
	if keep == "" {
		return temp(), nil
	}
	if !filepath.IsAbs(keep) {
		return "", fmt.Errorf("-reporttest.keep is %s, which is not an absolute path", keep)
	}
	if err := os.Mkdir(keep, 0o755); err != nil {
		return "", fmt.Errorf("-reporttest.keep: %v", err)
	}
	return keep, nil
}

// Commit writes each file named, by slash path, in a new scratch
// repository, commits what the report reads, and fails unless the commit
// contains exactly the files listed in want, one per line, in git's order.
func (s Step) Commit(t *testing.T, files []string, want string) {
	t.Helper()
	repo := t.TempDir()
	git(t, repo, gitInit...)
	for _, name := range files {
		if err := writeFile(filepath.Join(repo, filepath.FromSlash(name)), []byte(name+"\n")); err != nil {
			t.Fatal(err)
		}
	}
	s.commit(t, repo, "main")
	if got := git(t, repo, "ls-tree", "-r", "--name-only", "HEAD"); got != want {
		t.Errorf("the commit contains:\n%s\nwant:\n%s", got, want)
	}
}

func (e Edit) apply(t *testing.T, repo string) {
	t.Helper()
	if file, name, ok := subtree.SplitMember(e.Path); ok && e.To == "" {
		err := subtree.Rewrite(filepath.Join(repo, filepath.FromSlash(file)), func(m map[string][]byte) {
			data, found := m[name]
			switch {
			case !found:
				t.Fatalf("%s has no member %s", file, name)
			case e.Delete:
				delete(m, name)
			case bytes.Count(data, []byte(e.Old)) != 1:
				t.Fatalf("%s contains %q %d times, and the change replaces it once", e.Path, e.Old, bytes.Count(data, []byte(e.Old)))
			default:
				m[name] = bytes.Replace(data, []byte(e.Old), []byte(e.New), 1)
			}
		})
		if err != nil {
			t.Fatal(err)
		}
		return
	}
	p := filepath.Join(repo, filepath.FromSlash(e.Path))
	if e.Delete {
		if _, err := os.Lstat(p); err != nil {
			t.Fatal(err)
		}
		if err := os.RemoveAll(p); err != nil {
			t.Fatal(err)
		}
		return
	}
	if e.To != "" {
		if err := os.Rename(p, filepath.Join(repo, filepath.FromSlash(e.To))); err != nil {
			t.Fatal(err)
		}
		return
	}
	data, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	if n := bytes.Count(data, []byte(e.Old)); n != 1 {
		t.Fatalf("%s contains %q %d times, and the change replaces it once", e.Path, e.Old, n)
	}
	if err := os.WriteFile(p, bytes.Replace(data, []byte(e.Old), []byte(e.New), 1), 0o644); err != nil {
		t.Fatal(err)
	}
}

// updating reports whether the test runs in the project's update.
func (s Step) updating(t *testing.T) bool {
	t.Helper()
	switch v := os.Getenv(s.UpdateVar); v {
	case "":
		return false
	case "1":
		return true
	default:
		t.Fatalf("%s is set to %q; set it to 1 to run an update, or unset it", s.UpdateVar, v)
		return false
	}
}

// golden compares got with the file at name, or writes it there in an
// update.
func (s Step) golden(t *testing.T, update bool, name string, got []byte) {
	t.Helper()
	if update {
		if err := os.WriteFile(name, got, 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	want, err := os.ReadFile(name)
	if err != nil {
		t.Fatalf("%v\nRun %s=1 go test -count=1 ./... in walkthrough/sheets to write it, and read it.", err, s.UpdateVar)
	}
	if !bytes.Equal(got, want) {
		n, g, w := firstDiff(got, want)
		t.Errorf("%s differs from the report, first at line %d:\n\treport: %s\n\tgolden: %s\nIf the change is intended, run %s=1 go test -count=1 ./... in walkthrough/sheets and read the diff.", name, n, g, w, s.UpdateVar)
	}
}

// firstDiff returns the first line, counted from 1, at which got and want
// differ, and that line of each, quoted, or <end> where one has no such
// line.
func firstDiff(got, want []byte) (n int, g, w string) {
	gl, wl := strings.SplitAfter(string(got), "\n"), strings.SplitAfter(string(want), "\n")
	for n = 0; n < len(gl) && n < len(wl) && gl[n] == wl[n]; n++ {
	}
	line := func(lines []string) string {
		if n < len(lines) && lines[n] != "" {
			return strconv.Quote(lines[n])
		}
		return "<end>"
	}
	return n + 1, line(gl), line(wl)
}

// goEnv is the environment of each go command the test runs: this
// process's, with no GOFLAGS, the module system offline, on this toolchain
// and off any workspace, and the update variable only as updateVar sets it.
// The go env file applies, as it does to the caller's own go commands, and
// with this process's environment says where the toolchain keeps its
// caches. With the module system offline, a module missing from that
// module cache fails the build.
//
// The go command reads a variable that is empty from the go env file, so
// GOFLAGS is a space, which sets no flag and keeps the file's GOFLAGS out.
// GOWORK, GOPROXY and GOTOOLCHAIN are set, which keeps the file's out too.
func (s Step) goEnv(updateVar string) []string {
	var env []string
	for _, kv := range os.Environ() {
		k, _, _ := strings.Cut(kv, "=")
		switch k {
		case s.UpdateVar, "GOFLAGS", "GOWORK", "GOPROXY", "GOTOOLCHAIN":
			continue
		}
		env = append(env, kv)
	}
	env = append(env, "GOFLAGS= ", "GOWORK=off", "GOPROXY=off", "GOTOOLCHAIN=local")
	if updateVar != "" {
		env = append(env, updateVar)
	}
	return env
}

// buildHypercase builds the hypercase command into a temp dir, and returns
// its path. It builds in hypercase's own module, whose go.mod and go.sum
// list what the command needs, where this module's list what the toy needs.
//
// The command's source is outside this module, where go test doesn't look
// for what a test read, and the test's binary doesn't import the command or
// the report's packages. So go test can reuse a cached pass after a change
// to the report: run with -count=1 to see one.
func (s Step) buildHypercase(t *testing.T) string {
	t.Helper()
	exe := filepath.Join(t.TempDir(), "hypercase")
	cmd := exec.Command("go", "build", "-buildvcs=false", "-o", exe, "github.com/sdboyer/hypercase/cmd/hypercase")
	cmd.Dir = s.hypercaseRoot(t)
	cmd.Env = s.goEnv("")
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("building hypercase: %v\n%s", err, out)
	}
	return exe
}

// moduleRoot returns the directory of this module, which the test, run in
// the corpus root, finds by going up from it.
func (s Step) moduleRoot(t *testing.T) string {
	t.Helper()
	root, err := filepath.Abs(strings.Repeat(".."+string(filepath.Separator), strings.Count(path.Clean(s.Dir), "/")+1))
	if err != nil {
		t.Fatal(err)
	}
	return root
}

// hypercaseRoot returns the directory of hypercase's own module, which the
// toy's go.mod replaces hypercase by.
func (s Step) hypercaseRoot(t *testing.T) string {
	t.Helper()
	return filepath.Join(s.moduleRoot(t), "..", "..")
}

// scratch copies the toy into repo, a new git repository on the branch
// main: the module's go.mod, the sheet package, this package, which the
// corpus root's report test imports, and the corpus root. The module's
// go.mod replaces hypercase with a path relative to it, which the
// copy can't follow, so the copy builds with the go.mod scratch returns,
// which replaces hypercase by an absolute path, with the module's go.sum
// beside it in a temp dir outside the repository.
func (s Step) scratch(t *testing.T, repo string) (modfile string) {
	t.Helper()
	module := s.moduleRoot(t)
	for _, dir := range []string{"sheet", filepath.Join("internal", "reporttest"), filepath.FromSlash(s.Dir)} {
		copyDir(t, filepath.Join(module, dir), filepath.Join(repo, dir))
	}
	if strings.HasPrefix(s.Dir, "tutorial/") {
		copyFile(t, filepath.Join(module, "tutorial", "project.go"), filepath.Join(repo, "tutorial", "project.go"))
	}
	copyFile(t, filepath.Join(module, "go.mod"), filepath.Join(repo, "go.mod"))

	mod, err := os.ReadFile(filepath.Join(module, "go.mod"))
	if err != nil {
		t.Fatal(err)
	}
	mod, err = scratchModfile(mod, s.hypercaseRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	build := t.TempDir()
	modfile = filepath.Join(build, "go.mod")
	if err := os.WriteFile(modfile, mod, 0o644); err != nil {
		t.Fatal(err)
	}
	copyFile(t, filepath.Join(module, "go.sum"), filepath.Join(build, "go.sum"))

	git(t, repo, gitInit...)
	return modfile
}

// scratchModfile returns the toy's go.mod, mod, with its replace of
// hypercase by a path relative to it rewritten to replace hypercase by root.
// The path is quoted, so that every character of root is part of it.
func scratchModfile(mod []byte, root string) ([]byte, error) {
	const replace = "replace github.com/sdboyer/hypercase => ../..\n"
	if n := bytes.Count(mod, []byte(replace)); n != 1 {
		return nil, fmt.Errorf("go.mod contains %q %d times, and the copy rewrites it once", replace, n)
	}
	abs := "replace github.com/sdboyer/hypercase => " + strconv.Quote(root) + "\n"
	return bytes.Replace(mod, []byte(replace), []byte(abs), 1), nil
}

// gitInit makes the scratch repository, on main, with its objects named by
// SHA-1 whatever git's default, so that the page's commits are the same
// wherever the test runs.
var gitInit = []string{"init", "-q", "-b", "main", "--object-format=sha1"}

// copyDir copies the files under from to the same paths under to. In the
// module's update, another package can be writing them, each through a temp
// file that it renames over the file it replaces, so each file is as it was
// before such a write or after it. A listed temp file can be renamed away
// before it is read, and one copied is refused by the scratch update's root
// check, so copyDir skips temp files. It refuses what is neither a
// directory nor a regular file, a symlink among them, which the toy has
// none of.
func copyDir(t *testing.T, from, to string) {
	t.Helper()
	if err := copyTree(from, to); err != nil {
		t.Fatal(err)
	}
}

// copyTree is copyDir, returning the error it fails on.
func copyTree(from, to string) error {
	return filepath.WalkDir(from, func(p string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return err
		case d.IsDir() || archive.IsTemp(d.Name()):
			return nil
		case !d.Type().IsRegular():
			return fmt.Errorf("%s is not a regular file, and the copy refuses it", p)
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		rel, err := filepath.Rel(from, p)
		if err != nil {
			return err
		}
		return writeFile(filepath.Join(to, rel), data)
	})
}

func copyFile(t *testing.T, from, to string) {
	t.Helper()
	data, err := os.ReadFile(from)
	if err != nil {
		t.Fatal(err)
	}
	if err := writeFile(to, data); err != nil {
		t.Fatal(err)
	}
}

// writeFile writes data to the file at name, making its directory first.
func writeFile(name string, data []byte) error {
	if err := os.MkdirAll(filepath.Dir(name), 0o755); err != nil {
		return err
	}
	return os.WriteFile(name, data, 0o644)
}

// commit commits what the report reads, as it is in the working tree.
func (s Step) commit(t *testing.T, repo, msg string) {
	t.Helper()
	git(t, repo, append([]string{"add", "-A", "--", "go.mod"}, s.Read...)...)
	git(t, repo, "commit", "-q", "-m", msg)
}

// runUpdate runs s.Updates updates of s.Packages in the scratch module, at
// least one, then their normal run, which fails unless the updates wrote
// everything. Both build with -trimpath, which keeps the scratch module's
// directory, new in each run, out of the build cache's keys, so that the
// cache serves them.
func (s Step) runUpdate(t *testing.T, repo, modfile string) {
	t.Helper()
	gotest := func(env []string) ([]byte, error) {
		cmd := exec.Command("go", "test", "-modfile="+modfile, "-trimpath", "-count=1", "-run=^TestCorpus$", s.Packages)
		cmd.Dir = repo
		cmd.Env = env
		return cmd.CombinedOutput()
	}
	for range max(s.Updates, 1) {
		if out, err := gotest(s.goEnv(s.UpdateVar + "=1")); err != nil {
			t.Fatalf("the update: %v\n%s", err, out)
		}
	}
	if out, err := gotest(s.goEnv("")); err != nil {
		t.Fatalf("the normal run after the update: %v\n%s", err, out)
	}
}

// gitEnv is the environment of each git command, the report's included:
// git's configuration files switched off, the author, committer and dates
// fixed, and messages in English, so the commits, and what the report
// writes, are the same wherever the test runs.
func gitEnv() []string {
	return []string{
		"PATH=" + os.Getenv("PATH"),
		"LC_ALL=C",
		"GIT_CEILING_DIRECTORIES=" + os.TempDir(),
		"GIT_CONFIG_GLOBAL=" + os.DevNull,
		"GIT_CONFIG_NOSYSTEM=1",
		"GIT_AUTHOR_NAME=Sheets",
		"GIT_AUTHOR_EMAIL=sheets@example.com",
		"GIT_AUTHOR_DATE=2026-01-01T00:00:00Z",
		"GIT_COMMITTER_NAME=Sheets",
		"GIT_COMMITTER_EMAIL=sheets@example.com",
		"GIT_COMMITTER_DATE=2026-01-01T00:00:00Z",
	}
}

func git(t *testing.T, dir string, args ...string) string {
	t.Helper()
	cmd := exec.Command("git", args...)
	cmd.Dir = dir
	cmd.Env = gitEnv()
	out, err := cmd.Output()
	if err != nil {
		var exit *exec.ExitError
		if errors.As(err, &exit) {
			t.Fatalf("git %s: %v\n%s", strings.Join(args, " "), err, exit.Stderr)
		}
		t.Fatalf("git %s: %v", strings.Join(args, " "), err)
	}
	return string(out)
}

// report runs hypercase report in dir, and returns what it writes on
// stdout. It fails the test unless the command exits 0 and writes nothing
// on stderr.
func report(t *testing.T, hypercase, dir string, args ...string) []byte {
	t.Helper()
	var stdout, stderr bytes.Buffer
	cmd := exec.Command(hypercase, append([]string{"report"}, args...)...)
	cmd.Dir = dir
	cmd.Env = gitEnv()
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		t.Fatalf("hypercase report %s: %v\n%s", strings.Join(args, " "), err, stderr.Bytes())
	}
	if stderr.Len() > 0 {
		t.Errorf("hypercase report %s wrote to stderr:\n%s", strings.Join(args, " "), stderr.Bytes())
	}
	return stdout.Bytes()
}
