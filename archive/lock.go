package archive

import (
	"bytes"
	"errors"
	"io/fs"
	"os"

	"github.com/rogpeppe/go-internal/lockedfile"
	"github.com/sdboyer/hypercase/internal/hooks"
)

// LockFile is the name of a corpus root's lock file, in the root's
// testdata/ directory. Every update under the root takes it exclusively
// around each archive's write in its harness directory and around its
// stale step's deletions, and every run that reads another package's
// harness directory takes it shared around each archive's read, making it
// where it is missing. [Modify] takes it around each read-modify-write of
// an archive, and [CreateFile] and [RemoveFile] around a file's creation
// or removal. It is never renamed or removed, and git ignores it.
const LockFile = ".hypercase.lock"

// hook calls hooks.Modify, through which tests sequence the steps of
// [Modify], [RemoveFile] and [CreateFile].
func hook(step string) {
	if hooks.Modify != nil {
		hooks.Modify(step)
	}
}

// Modify is a read-modify-write of the archive at path, under the lock on
// the file at lockPath: it takes the lock, re-reads the archive, and calls
// fn with what it read, parsed and as the bytes it was parsed from. It
// writes the archive fn returns with [Write], by temp file and rename, and
// only then releases the lock. When fn returns nil, or an archive whose
// bytes are those read, nothing is written. An error from fn is returned,
// and nothing is written.
//
// The lock is an OS advisory lock, which the kernel releases when the
// process exits, however it exits. It is taken on a file of its own, never
// on the archive, because the rename replaces the archive's file: a waiter
// holding the old file would take a lock nobody else waits on.
func Modify(lockPath, path string, fn func(current *Archive, read []byte) (*Archive, error)) error {
	hook("lock")
	unlock, err := lockedfile.MutexAt(lockPath).Lock()
	if err != nil {
		return err
	}
	defer func() {
		hook("unlock")
		unlock()
	}()
	hook("locked")
	data, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	hook("read")
	next, err := fn(Parse(data), data)
	if err != nil || next == nil {
		return err
	}
	if bytes.Equal(next.Format(), data) {
		return nil
	}
	if err := Write(path, next); err != nil {
		return err
	}
	hook("renamed")
	return nil
}

// RemoveFile removes the named file while it holds the lock on the file at
// lockPath, as [Modify] does, around the removal alone. The lock orders the
// removal only with what else takes it, [Modify]'s writes, [CreateFile]'s
// creations and other removals: an update writes registries and findings
// files with [WriteFile], which takes no lock. A file that is already gone
// is no error.
func RemoveFile(lockPath, name string) error {
	hook("lock")
	unlock, err := lockedfile.MutexAt(lockPath).Lock()
	if err != nil {
		return err
	}
	defer func() {
		hook("unlock")
		unlock()
	}()
	hook("locked")
	if err := os.Remove(name); err != nil && !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	hook("removed")
	return nil
}

// CreateFile writes data as the named file, which doesn't exist yet, while
// it holds the lock on the file at lockPath, as [Modify] does. Under the
// lock, it refuses a name that exists with an error that
// errors.Is(err, fs.ErrExist) matches, and leaves that file as it was.
// Otherwise it writes the file with [WriteFile], through a temp file in
// the same directory, synced and renamed to the name, so a reader sees no
// file or the whole one, never part of one, and the new file's mode is
// 0644. A write that fails leaves no file and removes its temp file; a
// write cut short, as by a crash, leaves only the temp file.
//
// The lock orders the creation with what else takes it: other creations,
// [Modify]'s writes and [RemoveFile]'s removals. So two creations of one
// name never both write it, and a file another creation made while this
// one waited for the lock is refused. A writer that takes no lock is
// outside that order: a file it puts at the name after the check is
// replaced.
func CreateFile(lockPath, name string, data []byte) error {
	hook("lock")
	unlock, err := lockedfile.MutexAt(lockPath).Lock()
	if err != nil {
		return err
	}
	defer func() {
		hook("unlock")
		unlock()
	}()
	hook("locked")
	if _, err := os.Lstat(name); err == nil {
		return &fs.PathError{Op: "create", Path: name, Err: fs.ErrExist}
	} else if !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	if err := WriteFile(name, data); err != nil {
		return err
	}
	hook("renamed")
	return nil
}
