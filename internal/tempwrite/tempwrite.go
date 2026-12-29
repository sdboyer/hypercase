// Package tempwrite writes a file through a temp file in the same
// directory, renamed over it, so a reader sees the old file or the new
// one, never part of one.
package tempwrite

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"

	"github.com/sdboyer/hypercase/internal/hooks"
)

// Prefix starts the name of every temp file a write creates. A temp file
// sits beside the file it writes, and its name never ends in .txtar, so no
// run reads one as an archive.
const Prefix = ".hypercase-tmp-"

// Synced writes data to the named file through a temp file in the same
// directory, synced and renamed over it. The file keeps its mode; a new one
// is 0644. A failed write leaves the file as it was and removes the temp
// file. It is for the files people write, the archives, where a crash
// after the rename must not leave a file empty or cut short.
func Synced(name string, data []byte) error { return write(name, data, true) }

// Unsynced writes as Synced does, but doesn't sync the temp file before
// the rename. It is for the files an update writes in a harness
// directory, each of which an update writes again. A crash soon after the
// rename can leave one empty or cut short, where the file system had not
// yet written its bytes, and the next normal run fails on it: it compares
// an output or a corpus check's findings with what the run gives, and
// parses a registry. The rename still means no reader sees part of a file
// while the system runs. A sync costs some milliseconds a file on some
// systems, and an update of every case writes thousands.
func Unsynced(name string, data []byte) error { return write(name, data, false) }

func write(name string, data []byte, sync bool) (err error) {
	mode := fs.FileMode(0o644)
	if fi, err := os.Stat(name); err == nil {
		mode = fi.Mode().Perm()
	} else if !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	f, err := os.CreateTemp(filepath.Dir(name), Prefix+filepath.Base(name)+"-*")
	if err != nil {
		return err
	}
	tmp := f.Name()
	defer func() {
		if err != nil {
			os.Remove(tmp)
		}
	}()
	if _, err := f.Write(data); err != nil {
		f.Close()
		return err
	}
	if err := f.Chmod(mode); err != nil {
		f.Close()
		return err
	}
	if sync {
		if err := f.Sync(); err != nil {
			f.Close()
			return err
		}
	}
	if err := f.Close(); err != nil {
		return err
	}
	if hooks.AfterTemp != nil {
		if err := hooks.AfterTemp(tmp); err != nil {
			return err
		}
	}
	return os.Rename(tmp, name)
}
