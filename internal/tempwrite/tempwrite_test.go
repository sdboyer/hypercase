package tempwrite

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	"github.com/sdboyer/hypercase/internal/hooks"
)

// TestWrite: Synced and Unsynced each write a new file as 0644, rewrite a
// file keeping its mode, and, where the write fails before its rename,
// leave the file as it was and no temp file beside it.
func TestWrite(t *testing.T) {
	for _, tt := range []struct {
		name  string
		write func(string, []byte) error
	}{
		{"Synced", Synced},
		{"Unsynced", Unsynced},
	} {
		t.Run(tt.name, func(t *testing.T) {
			dir := t.TempDir()
			name := filepath.Join(dir, "outcome")
			check := func(when, want string, mode os.FileMode) {
				t.Helper()
				data, err := os.ReadFile(name)
				if err != nil || string(data) != want {
					t.Errorf("%s, the file has %q, %v; want %q", when, data, err, want)
				}
				if fi, err := os.Stat(name); err != nil || fi.Mode().Perm() != mode {
					t.Errorf("%s, the file's mode is %v, %v; want %v", when, fi.Mode().Perm(), err, mode)
				}
				entries, err := os.ReadDir(dir)
				if err != nil || len(entries) != 1 {
					t.Errorf("%s, the directory has %d entries, %v; want the file alone", when, len(entries), err)
				}
			}

			if err := tt.write(name, []byte("passed\n")); err != nil {
				t.Fatal(err)
			}
			check("after a write of a new file", "passed\n", 0o644)

			if err := os.Chmod(name, 0o600); err != nil {
				t.Fatal(err)
			}
			if err := tt.write(name, []byte("failed\n")); err != nil {
				t.Fatal(err)
			}
			check("after a rewrite", "failed\n", 0o600)

			hooks.AfterTemp = func(string) error { return errors.New("the disk is full") }
			err := tt.write(name, []byte("passed\n"))
			hooks.AfterTemp = nil
			if err == nil {
				t.Fatal("a write whose temp file failed returned no error")
			}
			check("after a write that failed before its rename", "failed\n", 0o600)
		})
	}
}

// TestWriteWithDir: UnsyncedWithDir makes a missing directory, its
// parents among them, with the file in it, 0755 and 0644, and leaves no
// temp directory beside it; where the write fails before its rename, it
// leaves no directory and no temp directory; and where the directory is
// there, it writes as Unsynced does.
func TestWriteWithDir(t *testing.T) {
	top := t.TempDir()
	parent := filepath.Join(top, "go")
	dir := filepath.Join(parent, "b")
	name := filepath.Join(dir, "registry.json")
	entries := func(d string) []string {
		t.Helper()
		es, err := os.ReadDir(d)
		if err != nil {
			t.Fatal(err)
		}
		var names []string
		for _, e := range es {
			names = append(names, e.Name())
		}
		return names
	}

	hooks.AfterTemp = func(string) error { return errors.New("the disk is full") }
	err := UnsyncedWithDir(name, []byte("{}\n"))
	hooks.AfterTemp = nil
	if err == nil {
		t.Fatal("a write whose temp directory failed returned no error")
	}
	if got := entries(parent); len(got) != 0 {
		t.Errorf("after a write that failed before its rename, %s has %q; want nothing", parent, got)
	}

	if err := UnsyncedWithDir(name, []byte("{}\n")); err != nil {
		t.Fatal(err)
	}
	if got := entries(parent); len(got) != 1 || got[0] != "b" {
		t.Errorf("after a write that made the directory, %s has %q; want b alone", parent, got)
	}
	if fi, err := os.Stat(dir); err != nil || fi.Mode().Perm() != 0o755 {
		t.Errorf("the directory's mode is %v, %v; want 0755", fi.Mode().Perm(), err)
	}
	if fi, err := os.Stat(name); err != nil || fi.Mode().Perm() != 0o644 {
		t.Errorf("the file's mode is %v, %v; want 0644", fi.Mode().Perm(), err)
	}

	if err := UnsyncedWithDir(name, []byte("{\"x\": 1}\n")); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(name); err != nil || string(data) != "{\"x\": 1}\n" {
		t.Errorf("after a rewrite, the file has %q, %v", data, err)
	}
	if got := entries(dir); len(got) != 1 {
		t.Errorf("after a rewrite, %s has %q; want the file alone", dir, got)
	}
}
