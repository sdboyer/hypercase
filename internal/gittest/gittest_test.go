package gittest

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

// TestNewObjectFormat: a repository New makes is SHA-1 under a git whose
// default is SHA-256, so no golden that holds a commit's name depends on
// git's default (#50). The git on PATH is a wrapper that makes SHA-256 its
// default, as GIT_DEFAULT_HASH does, since Env drops every GIT_ variable a
// caller sets. It sets PATH, so it can't run in parallel.
func TestNewObjectFormat(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the wrapper is a shell script")
	}
	real, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	dir := t.TempDir()
	body := "#!/bin/sh\n: \"${GIT_DEFAULT_HASH:=sha256}\"\nexport GIT_DEFAULT_HASH\nexec '" + real + "' \"$@\"\n"
	if err := os.WriteFile(filepath.Join(dir, "git"), []byte(body), 0o755); err != nil {
		t.Fatal(err)
	}
	t.Setenv("PATH", dir+string(os.PathListSeparator)+os.Getenv("PATH"))

	// The wrapper's git makes a repository SHA-256 where nothing says
	// otherwise, or the test below shows nothing.
	plain := &Repo{t: t, Dir: t.TempDir()}
	plain.Git("init", "-q")
	if got := strings.TrimSpace(plain.Git("rev-parse", "--show-object-format")); got != "sha256" {
		t.Fatalf("under the wrapper, git init makes a %s repository, want sha256", got)
	}

	r := New(t)
	if got := strings.TrimSpace(r.Git("rev-parse", "--show-object-format")); got != "sha1" {
		t.Errorf("New made a %s repository, want sha1", got)
	}
}

// TestCommitStartsNoMaintenance: a commit under Env starts none of git's
// automatic maintenance, which git otherwise starts after a commit, in a
// process detached from the commit's, so that a sandbox's commit leaves
// nothing at work in its .git, and no lock there. Git's trace of the
// commit records each process the commit starts, and none of them is
// maintenance or gc.
func TestCommitStartsNoMaintenance(t *testing.T) {
	t.Parallel()
	r := New(t)
	r.Write(map[string]string{"a.txt": "a\n"})
	r.Git("add", "-A")
	trace := filepath.Join(t.TempDir(), "trace.json")
	cmd := exec.Command("git", "commit", "-q", "-m", "a")
	cmd.Dir = r.Dir
	cmd.Env = append(Env(), "GIT_TRACE2_EVENT="+trace)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("git commit: %v\n%s", err, out)
	}
	data, err := os.ReadFile(trace)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(data), `"event":"start"`) {
		t.Fatalf("git's trace of the commit records no start, so it shows nothing:\n%s", data)
	}
	for _, line := range strings.Split(string(data), "\n") {
		if strings.Contains(line, `"event":"child_start"`) && (strings.Contains(line, `"maintenance"`) || strings.Contains(line, `"gc"`)) {
			t.Errorf("the commit started a process of git's maintenance:\n%s", line)
		}
	}
	if _, err := os.Lstat(filepath.Join(r.Dir, ".git", "objects", "maintenance.lock")); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("the commit left .git/objects/maintenance.lock: %v", err)
	}
}

// fatal is a test whose Fatalf records its message and goes on.
type fatal struct {
	testing.TB
	msg string
}

func (f *fatal) Helper() {}

func (f *fatal) Fatalf(format string, args ...any) { f.msg = fmt.Sprintf(format, args...) }

// TestInNoRepo: InNoRepo fails a test whose directory has a .git above it,
// naming the directory that has it.
func TestInNoRepo(t *testing.T) {
	t.Parallel()
	top := t.TempDir()
	dir := filepath.Join(top, "a", "b")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(top, ".git"), []byte("gitdir: elsewhere\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	f := &fatal{TB: t}
	InNoRepo(f, dir)
	want := top + " has a .git, so " + dir + " is in a git repository, and this test needs a directory in none.\nRun the tests with the temp dir, $TMPDIR, outside every git repository."
	if f.msg != want {
		t.Errorf("InNoRepo fails the test with %q, want %q", f.msg, want)
	}
}
