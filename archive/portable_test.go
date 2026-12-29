package archive_test

import (
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"golang.org/x/mod/module"
)

// TestUnportable: each rule of Unportable refuses the names it names, and
// takes the names beside them that every checkout keeps.
func TestUnportable(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		names []string
		want  []string // each problem, as Problem.String gives it
	}{
		{[]string{"out/a/x.txt", "out/a/sub/Y.txt", "via/b/tree/résumé.txt", "out/a/.gitignore", "out/a/git~2", "out/a/con2", "out/a/com10"}, nil},
		{[]string{"out/a/.git/x"}, []string{`out/a/.git/x: git commits no file whose path has an element named ".git"`}},
		{[]string{"out/a/.git"}, []string{`out/a/.git: git commits no file whose path has an element named ".git"`}},
		{[]string{"out/a/.GIT"}, []string{`out/a/.GIT: git commits no file whose path has an element named ".GIT"`}},
		{[]string{"out/a/GIT~1"}, []string{`out/a/GIT~1: git commits no file whose path has an element named "GIT~1"`}},
		{[]string{"out/a/.git /x"}, []string{`out/a/.git /x: git commits no file whose path has an element named ".git "`}},
		{[]string{"out/a/git~1 "}, []string{`out/a/git~1 : git commits no file whose path has an element named "git~1 "`}},
		{[]string{"out/a/x:y"}, []string{`out/a/x:y: a Go module can't have a file of that name: it has the character ':'`}},
		{[]string{"out/a/x\ny"}, []string{`"out/a/x\ny": a Go module can't have a file of that name: it has the character '\n'`}},
		{[]string{"out/a/x\xffy"}, []string{`"out/a/x\xffy": a Go module can't have a file of that name: it isn't UTF-8`}},
		{[]string{"out/a/x."}, []string{`out/a/x.: a Go module can't have a file of that name: an element of its path, "x.", ends in a dot`}},
		{[]string{"out/a/.../x"}, []string{`out/a/.../x: a Go module can't have a file of that name: an element of its path, "...", is only dots`}},
		{[]string{"out/a//x"}, []string{`out/a//x: a Go module can't have a file of that name: an element of its path is empty`}},
		{[]string{"out/a/Con.txt"}, []string{`out/a/Con.txt: a Go module can't have a file of that name: Windows reserves the name Con`}},
		{[]string{"out/a/lpt9/x"}, []string{`out/a/lpt9/x: a Go module can't have a file of that name: Windows reserves the name lpt9`}},
		{[]string{"out/a/.hypercase-tmp-x"}, []string{"out/a/.hypercase-tmp-x: its name starts with .hypercase-tmp-, a prefix hypercase reserves for the temp files of its writes"}},
		{[]string{"perturbation/p/go/in/do/.hypercase-tmp-values.txt-123"}, []string{"perturbation/p/go/in/do/.hypercase-tmp-values.txt-123: its name starts with .hypercase-tmp-, a prefix hypercase reserves for the temp files of its writes"}},
		// A reader takes a file for a temp file by its name alone, so a
		// directory may have the prefix, and a name may have it later on.
		{[]string{"out/a/.hypercase-tmp-x/y", "out/a/x.hypercase-tmp-"}, nil},
		{[]string{"out/a/A1", "out/a/a1"}, []string{"out/a/a1: it differs from out/a/A1 only in case, and a disk that ignores case keeps the two as one"}},
		{[]string{"out/a/Sub/x", "out/a/sub/y"}, []string{"out/a/sub: it differs from out/a/Sub only in case, and a disk that ignores case keeps the two as one"}},
		{[]string{"out/a/sub", "out/a/SUB/y"}, []string{"out/a/SUB: it differs from out/a/sub only in case, and a disk that ignores case keeps the two as one"}},
		{[]string{"out/a/É", "out/a/é"}, []string{"out/a/é: it differs from out/a/É only in case, and a disk that ignores case keeps the two as one"}},
		{[]string{"out/a/x", "out/b/X"}, nil},
		// é composed and as e with a combining accent differ only in their
		// Unicode normal form, and a Go module refuses the accent, which is
		// no letter.
		{[]string{"out/a/\u00e9", "out/a/e\u0301"}, []string{"out/a/e\u0301: a Go module can't have a file of that name: it has the character '\u0301'"}},
		// Names Unportable passes, though a disk may not keep them as they
		// are: one that ends in a space, and two that differ only in their
		// Unicode normal form, the Hangul syllable 한 composed and as its
		// three letters. Whether it refuses them is open in hypercase#248.
		{[]string{"out/a/x "}, nil},
		{[]string{"out/a/\ud55c", "out/a/\u1112\u1161\u11ab"}, nil},
	} {
		var got []string
		for _, p := range archive.Unportable(tt.names) {
			got = append(got, p.String())
		}
		if strings.Join(got, "\n") != strings.Join(tt.want, "\n") {
			t.Errorf("Unportable(%q):\n%s\nwant:\n%s", tt.names, strings.Join(got, "\n"), strings.Join(tt.want, "\n"))
		}
	}
}

// TestUnportableGoModule: the names Unportable refuses for a Go module are
// those module.CheckFilePath refuses, over each rune up to U+04FF and some
// beyond, alone and inside a name, and the names Windows reserves.
func TestUnportableGoModule(t *testing.T) {
	t.Parallel()
	var names []string
	runes := []rune{0x2160, 0x2070, 0x4E00, 0x10400, 0xFFFD, 0xFEFF, 0x200B, 0x1F600}
	for r := rune(0); r <= 0x4FF; r++ {
		runes = append(runes, r)
	}
	for _, r := range runes {
		names = append(names, string(r), "a"+string(r)+"b", "x/"+string(r))
	}
	for _, n := range []string{"con", "CON.txt", "con.tar.gz", "aux", "Nul", "prn", "COM1", "com9.x", "COM0", "COM10", "LPT1", "lpt0", "conx", "x/aux/y", "a.", "..", "...", "a..b", ".a", "", "a//b", "/a", "a/", "\xff", "a b", " a", "a ", "-a", "~a~1"} {
		names = append(names, n)
	}
	for _, n := range names {
		var refused bool
		for _, p := range archive.Unportable([]string{n}) {
			refused = refused || strings.Contains(p.Msg, "a Go module can't have")
		}
		if want := module.CheckFilePath(n) != nil; refused != want {
			t.Errorf("Unportable refuses %q: %v, and module.CheckFilePath: %v", n, refused, want)
		}
	}
}
