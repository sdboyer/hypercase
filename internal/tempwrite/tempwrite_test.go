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
