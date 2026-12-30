// Package walk walks a corpus root's testdata/ as the root-package check,
// hypercase strip and an update read it. The check and strip find the
// same files and refuse the same symbolic links, an update refuses those
// and any in the directories they pass over, and a run those in the
// corpora it reads, all in the same words. It lists a corpus's directory
// ([Inputs]) for every reader of a corpus's inputs, and tells by its path
// which file is an archive of the corpus root, so the check and strip
// agree on which archives strip strips. It doesn't import testing.
package walk

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"sync"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/root"
)

// Testdata calls file with each file under td, a corpus root's testdata/,
// in lexical order. It knows no language. It passes over td's hypercase/,
// the repository's registries where the corpus root is the repository's
// top; over each directory in others, by its path on disk, the other
// corpus roots the repository's registries name; and over each directory
// below td with a testdata/hypercase/ of its own, as root.HasRegistries
// tells one: the top of another repository, or of a copy of one, as each
// of hypercase's fixtures is. It returns the walk's error, which ends it.
//
// No file under a corpus root's testdata/, td included, is a symbolic
// link. Testdata follows none: it returns, in links, each one it reaches,
// whatever it names, and calls file with none of them.
func Testdata(td string, others []string, file func(p string, d fs.DirEntry)) (links []string, err error) {
	return walkTestdata(td, others, true, file)
}

// Others returns the corpus roots among roots, the corpus roots of the
// repository whose top is top, on disk, other than own, each by its path
// on disk, as [Testdata] takes them.
func Others(top string, own root.RepoDir, roots []root.RepoDir) []string {
	var out []string
	for _, c := range roots {
		if c != own {
			out = append(out, filepath.Join(top, filepath.FromSlash(c.Dir())))
		}
	}
	return out
}

// Links returns each symbolic link under dir, dir included, in lexical
// order, or else the first error a walk in that order meets. It follows
// none, and passes over no directory: an update writes in the
// repository's testdata/hypercase/ and in each corpus's directory, which
// may have another corpus root in it, and a run reads a corpus's
// directory whole, so each refuses a link anywhere under the directory it
// writes in or reads.
//
// It reads the directories at each depth several at once: a harness
// directory has a directory for each case of each archive, which reads
// one after another would wait on in turn.
func Links(dir string) (links []string, err error) {
	fi, err := os.Lstat(dir)
	switch {
	case err != nil:
		return nil, err
	case fi.Mode()&fs.ModeSymlink != 0:
		return []string{dir}, nil
	case !fi.IsDir():
		return nil, nil
	}
	// The first directory, in lexical order, that couldn't be read, and
	// why.
	var failed string
	for level := []string{dir}; len(level) > 0; {
		read := readDirs(level)
		var below []string
		for i, rd := range read {
			if rd.err != nil {
				if err == nil || lexical(level[i], failed) < 0 {
					failed, err = level[i], rd.err
				}
				continue
			}
			for _, e := range rd.entries {
				p := filepath.Join(level[i], e.Name())
				switch {
				case e.Type()&fs.ModeSymlink != 0:
					links = append(links, p)
				case e.IsDir():
					below = append(below, p)
				}
			}
		}
		level = below
	}
	if err != nil {
		return nil, err
	}
	slices.SortFunc(links, lexical)
	return links, nil
}

// A dirRead is what os.ReadDir gave for a directory.
type dirRead struct {
	entries []fs.DirEntry
	err     error
}

// readDirs reads each of dirs, several at once, and returns what it read,
// in their order.
func readDirs(dirs []string) []dirRead {
	read := make([]dirRead, len(dirs))
	next := make(chan int)
	var wg sync.WaitGroup
	for range min(runtime.GOMAXPROCS(0), len(dirs)) {
		wg.Go(func() {
			for i := range next {
				read[i].entries, read[i].err = os.ReadDir(dirs[i])
			}
		})
	}
	for i := range dirs {
		next <- i
	}
	close(next)
	wg.Wait()
	return read
}

// lexical compares two paths on disk in the order a walk in lexical order
// reaches them: each directory before what is under it, and the entries
// of a directory in the order of their names.
func lexical(a, b string) int {
	sep := string(filepath.Separator)
	return strings.Compare(strings.ReplaceAll(a, sep, "\x00"), strings.ReplaceAll(b, sep, "\x00"))
}

// LinksOutside returns each symbolic link under dir, dir included, as
// Links does, but passes over skip, a directory under dir, and what is
// under it: an update walks the repository's testdata/ so, and walks only
// its own harness directory under testdata/hypercase/, where it writes.
func LinksOutside(dir, skip string) (links []string, err error) {
	err = filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return err
		case d.Type()&fs.ModeSymlink != 0:
			links = append(links, p)
		case p == skip && d.IsDir():
			return filepath.SkipDir
		}
		return nil
	})
	return links, err
}

// walkTestdata walks td for Testdata, passing over others, or for Links,
// where pass is false and it passes over no directory.
func walkTestdata(td string, others []string, pass bool, file func(p string, d fs.DirEntry)) (links []string, err error) {
	registries := filepath.Join(td, archive.RegistriesDir)
	err = filepath.WalkDir(td, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.Type()&fs.ModeSymlink != 0 {
			links = append(links, p)
			return nil
		}
		if d.IsDir() {
			if pass && (p == registries || p != td && (slices.Contains(others, p) || root.HasRegistries(p))) {
				return filepath.SkipDir
			}
			return nil
		}
		file(p, d)
		return nil
	})
	return links, err
}

// ArchivesOutside returns each file under td, a corpus root's testdata/,
// that [Testdata] reaches, passing over others, and whose name
// [root.ArchiveName] takes as an archive's, but those in the directory of
// one of corpora, by its name, or below it: an archive directly in td, or
// in a directory of no corpus among them. They come in the walk's order.
// It returns what Testdata returns besides: each symbolic link it reaches,
// and the walk's error. It is the one rule of which archives lie outside a
// set of corpora, which the root-package check, hypercase strip and a
// hypothesis's hint share.
func ArchivesOutside(td string, others []string, corpora map[string]bool) (archives, links []string, err error) {
	links, err = Testdata(td, others, func(p string, d fs.DirEntry) {
		dir := path.Dir(root.Rel(td, p))
		top, _, _ := strings.Cut(dir, "/")
		if _, ok := root.ArchiveName(d.Name()); ok && (dir == "." || !corpora[top]) {
			archives = append(archives, p)
		}
	})
	return archives, links, err
}

// LinkFix is the fix for the symbolic links [LinkReason] words: a format
// for the word it gives for them.
const LinkFix = "Remove %s, or replace it with a copy of what it names, if it names anything"

// oneLink words why the one symbolic link under testdata/, named name, is
// refused.
func oneLink(name string) string { return "testdata/ holds no symbolic links: " + name + " is one" }

// LinkReason words why the symbolic links [Testdata] returned for td are
// refused, naming each with name, and gives the word [LinkFix] takes for
// them: "it" for one, "each" for more. The root-package check, hypercase
// strip and an update word their refusals with it, so the three give one
// reason and one fix.
func LinkReason(td string, links []string, name func(string) string) (reason, it string) {
	switch {
	case len(links) == 1 && links[0] == td:
		return name(td) + " is a symbolic link, and a corpus root's testdata/ is a directory that holds none", "it"
	case len(links) == 1:
		return oneLink(name(links[0])), "it"
	}
	names := make([]string, len(links))
	for i, l := range links {
		names[i] = name(l)
	}
	return "testdata/ holds no symbolic links: " + strings.Join(names[:len(names)-1], ", ") + " and " + names[len(names)-1] + " are links", "each"
}

// IsFile reports whether p names a regular file.
func IsFile(p string) bool {
	fi, err := os.Stat(p)
	return err == nil && fi.Mode().IsRegular()
}

// CheckPath reports why path is no archive of the corpus root, or nil
// when it is one: a file of a corpus's directory,
// testdata/<corpus>/<archive>.txtar under the root, where the corpus's
// directory is not checks, the name of a harness directory's directory of
// corpus checks' findings, and each name follows the naming rule. Only
// such an archive's cases run, so only its cases' files are ones an update
// writes. The error ends with the fix:
// it is a [*PathError], but where the path can't be made relative to the
// root.
func CheckPath(root, path string) error {
	absRoot, err := filepath.Abs(root)
	if err != nil {
		return err
	}
	absPath, err := filepath.Abs(path)
	if err != nil {
		return err
	}
	rel, err := filepath.Rel(absRoot, absPath)
	if err != nil {
		return err
	}
	if e := ArchivePath(filepath.ToSlash(rel)); e != nil {
		return e
	}
	return nil
}

// CheckFile refuses a file the runner reads no input from, by the rule of
// an archive of a corpus root, [ArchivePath], for a reader that isn't
// given the corpus root: it judges the last three elements of abs, the
// file's absolute path, when the first of them is testdata, as an input's
// are, corpus testdata/'s among them, and otherwise the path from its
// nearest directory named testdata, whose refusal says where an archive
// is. Its message names the file p, as the reader was given it.
func CheckFile(p, abs string) error {
	parts := strings.Split(filepath.ToSlash(abs), "/")
	n := len(parts)
	rel := parts[n-1]
	if n >= 3 && root.IsTestdata(parts[n-3]) {
		rel = strings.Join(parts[n-3:], "/")
	} else {
		for i := n - 1; i >= 0; i-- {
			if root.IsTestdata(parts[i]) {
				rel = strings.Join(parts[i:], "/")
				break
			}
		}
	}
	if e := ArchivePath(rel); e != nil {
		return fmt.Errorf("%s: %s, so no run reads it as an input.\n%s.", p, e.Reason, e.Fix)
	}
	return nil
}

// A PathError says why a path is no archive of the corpus root, and what
// to do about it.
type PathError struct {
	Reason, Fix string
}

func (e *PathError) Error() string { return e.Reason + ". " + e.Fix }

// ArchivePath is [CheckPath]'s rule for rel, a slash path relative to the
// corpus root.
func ArchivePath(rel string) *PathError {
	file := rel[strings.LastIndex(rel, "/")+1:]
	name, isArchive := root.ArchiveName(file)
	below, under := root.CutTestdata(rel)
	parts := strings.Split(below, "/")
	const nameOne = "Name an archive of the corpus root, testdata/<corpus>/<archive>.txtar under it"
	switch {
	case !under || below == "":
		return &PathError{"it is not under the corpus root's testdata/, where a corpus's archives are", nameOne}
	case !isArchive:
		return &PathError{notTxtar(file), nameOne}
	case len(parts) == 1:
		return &PathError{"an archive belongs in a corpus's directory, testdata/<corpus>/, and this one is directly in testdata/", "Move it into one, or delete it"}
	case len(parts) > 2:
		return &PathError{fmt.Sprintf("an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/%s/, so it is no input", parts[0]), "Move it into a corpus's directory, or delete it"}
	case !archive.ValidName(parts[0]):
		return &PathError{fmt.Sprintf("the directory's name, %q, breaks the naming rule: %s, so no corpus has it", parts[0], archive.NameRule), "Rename the directory"}
	case !archive.ValidCorpusDir(parts[0]):
		return &PathError{fmt.Sprintf("testdata/%s/ is reserved for %s, so no corpus has the directory", parts[0], archive.ReservedFor(parts[0])), "Move the archive into a corpus's directory, or delete it"}
	case !archive.ValidName(name):
		return &PathError{badName(name), renameArchive}
	}
	return nil
}

// notTxtar says why a file named file is no archive.
func notTxtar(file string) string {
	return fmt.Sprintf("an archive's file name ends in .txtar, and %s doesn't", file)
}

// badName says why a file named <name>.txtar is no archive, and
// renameArchive is the fix.
func badName(name string) string {
	return fmt.Sprintf("the archive's name, %q, breaks the naming rule: %s, so none of its cases run, and no update writes its files", name, archive.NameRule)
}

const renameArchive = "Rename the archive"

// An Input is an archive a corpus's directory lists.
type Input struct {
	Name string // the archive's name: its file's name, less .txtar
	Path string // the file's path in the tree listed
}

// Inputs lists the archives of dir, a corpus's directory in fsys, in
// lexical order. It is the one rule of which files of a corpus's
// directory are inputs, which the run, the corpus checks, the
// root-package check, hypercase strip, hypercase sections, the report,
// the view and snapshot.ReadMerged share.
//
// It passes over each entry whose name Go ignores, one starting with . or
// _, such as an editor's lock file, but a temp file a write left
// ([archive.IsTemp]), which it refuses as a write cut short. inFlight
// says that other writes may be in flight in dir, as during an update,
// where other packages write, or before the corpus root's lock is taken,
// while snapshot may be writing an archive under it: it passes over a
// temp file then, since it may be one of theirs. Every other entry must
// be a regular file named <name>.txtar, whose name follows the naming
// rule, and is an input. It refuses any other entry, with an
// [*EntryError], as soon as it finds it: a symbolic link, a directory,
// any other file that isn't a regular one, a file whose name doesn't end
// in .txtar, and one whose archive's name breaks the naming rule. A dir
// that doesn't exist lists no input, and one that is itself a symbolic
// link, as [fs.Lstat] tells, is refused, and nothing is read through it.
func Inputs(fsys fs.FS, dir string, inFlight bool) ([]Input, error) {
	fi, err := fs.Lstat(fsys, dir)
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return nil, nil
	case err != nil:
		return nil, err
	case fi.Mode()&fs.ModeSymlink != 0:
		return nil, &EntryError{Path: dir, Dir: true, Reason: "it is a symbolic link", Fix: fmt.Sprintf(LinkFix, "it")}
	}
	entries, err := fs.ReadDir(fsys, dir)
	if err != nil {
		return nil, err
	}
	var inputs []Input
	for _, e := range entries {
		p := path.Join(dir, e.Name())
		name, isArchive := root.ArchiveName(e.Name())
		refuse := func(reason, fix string) error { return &EntryError{Path: p, Reason: reason, Fix: fix} }
		const moveOut = "Move it out of the corpus's directory, or delete it"
		switch {
		case archive.IsTemp(e.Name()) && inFlight:
		case archive.IsTemp(e.Name()):
			return nil, refuse("", "Delete it")
		case root.Ignored(e.Name()):
		case e.Type()&fs.ModeSymlink != 0:
			return nil, refuse("it is a symbolic link, and an archive is a regular file", fmt.Sprintf(LinkFix, "it"))
		case e.IsDir():
			return nil, refuse("it is a directory, and an archive is a regular file directly in its corpus's directory", moveOut)
		case !e.Type().IsRegular():
			return nil, refuse("it is not a regular file, and an archive is one", moveOut)
		case !isArchive:
			return nil, refuse(notTxtar(e.Name()), "If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it")
		case !archive.ValidName(name):
			return nil, refuse(badName(name), renameArchive)
		default:
			inputs = append(inputs, Input{Name: name, Path: p})
		}
	}
	return inputs, nil
}

// An EntryError says why an entry of a corpus's directory is no input,
// or why the directory itself is listed by no reader, and what to do about
// it.
type EntryError struct {
	Path string // the entry's path in the tree listed, or the directory's
	// Dir says the directory itself is refused: it is a symbolic link.
	Dir bool
	// Reason says why the entry is no archive a run reads, or is "" for
	// a temp file a write left.
	Reason string
	Fix    string
}

// What says what the entry is, naming it name: a temp file left by a
// write that was cut short, or no archive a run reads, and why; or, for
// the directory itself, a symbolic link, in the words [LinkReason] gives
// one.
func (e *EntryError) What(name string) string {
	switch {
	case e.Dir:
		return oneLink(name)
	case e.Reason == "":
		return name + " is a temp file left by a write that was cut short"
	}
	return name + " is no archive a run reads: " + e.Reason
}

// Message is the refusal of the entry, naming it name: what it is, then a
// line with the fix.
func (e *EntryError) Message(name string) string { return e.What(name) + ".\n" + e.Fix + "." }

func (e *EntryError) Error() string { return e.Message(e.Path) }
