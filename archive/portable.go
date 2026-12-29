package archive

import (
	"fmt"
	"path"
	"slices"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/sdboyer/hypercase/internal/tempwrite"
)

// Unportable reports each of names, the paths of files an update writes,
// that one of four checks refuses: one with a path element git refuses,
// .git or its Windows short name git~1, in any case and with any trailing
// spaces or dots; one a Go module can't have, by the rule of
// golang.org/x/mod/module.CheckFilePath, such as a name Windows reserves
// or one with a character like ':'; one whose name starts with
// .hypercase-tmp-, the prefix of a temp file a write makes beside the file
// it writes, which a reader takes for one left by a write cut short; and
// one that differs only in case from another, or from another's directory,
// which a disk that ignores case keeps as one file. It checks nothing
// else: a name that ends in a space passes, and so do two names that
// differ only in their Unicode normal form, where neither has a character
// a Go module refuses. A name that isn't UTF-8, or has a character that
// isn't printable, is quoted.
func Unportable(names []string) []Problem {
	var ps []Problem
	seen := map[string]string{} // a path or a directory, by its folded form
	// kept are the directories seen with no other of their fold before
	// them, which a later path under them needs no fold of: an archive's
	// files share most of their directories.
	kept := map[string]bool{}
	for _, n := range names {
		shown := n
		if !utf8.ValidString(n) || strings.ContainsFunc(n, func(r rune) bool { return !unicode.IsPrint(r) }) {
			shown = strconv.Quote(n)
		}
		if e, ok := gitElem(n); ok {
			ps = append(ps, Problem{Section: shown, Msg: fmt.Sprintf("git commits no file whose path has an element named %q", e)})
			continue
		}
		if why := goModuleRefuses(n); why != "" {
			ps = append(ps, Problem{Section: shown, Msg: "a Go module can't have a file of that name: " + why})
			continue
		}
		if strings.HasPrefix(path.Base(n), tempwrite.Prefix) {
			ps = append(ps, Problem{Section: shown, Msg: "its name starts with " + tempwrite.Prefix + ", a prefix hypercase reserves for the temp files of its writes"})
			continue
		}
		var prefixes []string
		for d := path.Dir(n); d != "."; d = path.Dir(d) {
			prefixes = append(prefixes, d)
		}
		for i := len(prefixes) - 1; i >= -1; i-- {
			p := n
			if i >= 0 {
				p = prefixes[i]
				if kept[p] {
					continue
				}
			}
			k := fold(p)
			if prev, ok := seen[k]; ok && prev != p {
				ps = append(ps, Problem{Section: p, Msg: fmt.Sprintf("it differs from %s only in case, and a disk that ignores case keeps the two as one", prev)})
				break
			}
			seen[k] = p
			if i >= 0 {
				kept[p] = true
			}
		}
	}
	return ps
}

// gitElem returns the element of p, a slash path, that git refuses in a
// file's path, and whether p has one.
func gitElem(p string) (string, bool) {
	for e := range strings.SplitSeq(p, "/") {
		switch fold(strings.TrimRight(e, " .")) {
		case ".git", "git~1":
			return e, true
		}
	}
	return "", false
}

// fold returns s with each letter lowercased, by its simple mapping, so
// that two names a disk that ignores case keeps as one have one fold.
func fold(s string) string { return strings.Map(unicode.ToLower, s) }

// goModuleRefuses says why a Go module can't have a file at p, a slash
// path, by the rule of golang.org/x/mod/module.CheckFilePath, or returns ""
// where it can.
func goModuleRefuses(p string) string {
	if !utf8.ValidString(p) {
		return "it isn't UTF-8"
	}
	for e := range strings.SplitSeq(p, "/") {
		switch short, _, _ := strings.Cut(e, "."); {
		case e == "":
			return "an element of its path is empty"
		case strings.Count(e, ".") == len(e):
			return fmt.Sprintf("an element of its path, %q, is only dots", e)
		case strings.HasSuffix(e, "."):
			return fmt.Sprintf("an element of its path, %q, ends in a dot", e)
		case strings.ContainsFunc(e, func(r rune) bool { return !fileNameOK(r) }):
			i := strings.IndexFunc(e, func(r rune) bool { return !fileNameOK(r) })
			r, _ := utf8.DecodeRuneInString(e[i:])
			return fmt.Sprintf("it has the character %q", r)
		case windowsReserved(short):
			return fmt.Sprintf("Windows reserves the name %s", short)
		}
	}
	return ""
}

// fileNameOK reports whether a Go module's file name may have r: an ASCII
// letter or digit, a space, one of !#$%&()+,-.=@[]^_{}~, or a letter
// beyond ASCII.
func fileNameOK(r rune) bool {
	if r < utf8.RuneSelf {
		return '0' <= r && r <= '9' || 'A' <= r && r <= 'Z' || 'a' <= r && r <= 'z' || strings.ContainsRune("!#$%&()+,-.=@[]^_{}~ ", r)
	}
	return unicode.IsLetter(r)
}

// windowsReserved reports whether Windows reserves s as a file name, in
// any case.
func windowsReserved(s string) bool {
	return slices.ContainsFunc(windowsNames, func(n string) bool { return strings.EqualFold(n, s) })
}

// windowsNames are the file names Windows reserves.
var windowsNames = []string{"CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"}
