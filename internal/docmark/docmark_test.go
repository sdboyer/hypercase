package docmark

import (
	"reflect"
	"testing"
)

// A marker names a path under walkthrough/. A source or a tree marker may
// instead name the harness directory of a package under walkthrough/, or a
// path under one, in any language's directory; a sections or a matrix
// marker may not, and no marker names another package's harness directory.
func TestParseMarker(t *testing.T) {
	for _, tc := range []struct {
		name, line string
		want       Marker
		err        string
	}{
		{
			name: "source",
			line: "<!-- source: walkthrough/sheets/step02/evaluate_test.go#loop -->",
			want: Marker{Kind: Source, Text: "walkthrough/sheets/step02/evaluate_test.go#loop", Path: "walkthrough/sheets/step02/evaluate_test.go", Region: "loop", Names: []string{}},
		},
		{
			name: "source of a harness directory's file",
			line: "<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step04/sheet/loop/out/evaluate/error.txt -->",
			want: Marker{Kind: Source, Text: "testdata/hypercase/go/walkthrough~sheets~tutorial~step04/sheet/loop/out/evaluate/error.txt", Path: "testdata/hypercase/go/walkthrough~sheets~tutorial~step04/sheet/loop/out/evaluate/error.txt", Names: []string{}},
		},
		{
			name: "tree of a harness directory",
			line: "<!-- tree: testdata/hypercase/go/walkthrough~sheets~tutorial~step03 -->",
			want: Marker{Kind: Tree, Text: "testdata/hypercase/go/walkthrough~sheets~tutorial~step03", Path: "testdata/hypercase/go/walkthrough~sheets~tutorial~step03", Names: []string{}},
		},
		{
			name: "tree of a directory under a harness directory, in another language's directory",
			line: "<!-- tree: testdata/hypercase/rust/walkthrough~sheets/sheet -->",
			want: Marker{Kind: Tree, Text: "testdata/hypercase/rust/walkthrough~sheets/sheet", Path: "testdata/hypercase/rust/walkthrough~sheets/sheet", Names: []string{}},
		},
		{
			name: "tree under walkthrough",
			line: "<!-- tree: walkthrough/sheets/tutorial/step03/testdata -->",
			want: Marker{Kind: Tree, Text: "walkthrough/sheets/tutorial/step03/testdata", Path: "walkthrough/sheets/tutorial/step03/testdata", Names: []string{}},
		},
		{
			name: "sections",
			line: "<!-- sections: walkthrough/sheets/tutorial/step07/testdata/sheet/twice.txtar variant/cycle/ in/ -->",
			want: Marker{Kind: Sections, Text: "walkthrough/sheets/tutorial/step07/testdata/sheet/twice.txtar variant/cycle/ in/", Path: "walkthrough/sheets/tutorial/step07/testdata/sheet/twice.txtar", Names: []string{"variant/cycle/", "in/"}},
		},
		{
			name: "tree of two directories",
			line: "<!-- tree: walkthrough/a walkthrough/b -->",
			err:  "malformed marker; want " + Forms,
		},
		{
			name: "tree without a path",
			line: "<!-- tree: -->",
			err:  "malformed marker; want " + Forms,
		},
		{
			name: "the harness directory of a package outside walkthrough",
			line: "<!-- tree: testdata/hypercase/go/cmd~hypercase -->",
			err:  "the marker names testdata/hypercase/go/cmd~hypercase, which is not under walkthrough/ or " + Harnesses,
		},
		{
			name: "the top's harness directory",
			line: "<!-- source: testdata/hypercase/go/~/registry.json -->",
			err:  "the marker names testdata/hypercase/go/~/registry.json, which is not under walkthrough/ or " + Harnesses,
		},
		{
			name: "a language's directory",
			line: "<!-- tree: testdata/hypercase/go -->",
			err:  "the marker names testdata/hypercase/go, which is not under walkthrough/ or " + Harnesses,
		},
		{
			name: "no language",
			line: "<!-- tree: testdata/hypercase/Go!/walkthrough~sheets -->",
			err:  "the marker names testdata/hypercase/Go!/walkthrough~sheets, which is not under walkthrough/ or " + Harnesses,
		},
		{
			name: "out of a harness directory",
			line: "<!-- source: testdata/hypercase/go/walkthrough~sheets/../x -->",
			err:  "the marker names testdata/hypercase/go/walkthrough~sheets/../x, which is not under walkthrough/ or " + Harnesses,
		},
		{
			name: "sections of a harness directory's file",
			line: "<!-- sections: testdata/hypercase/go/walkthrough~sheets/sheet/x in/ -->",
			err:  "the marker names testdata/hypercase/go/walkthrough~sheets/sheet/x, which is not under walkthrough/",
		},
		{
			name: "matrix of a harness directory",
			line: "<!-- matrix: testdata/hypercase/go/walkthrough~sheets evaluate -->",
			err:  "the marker names testdata/hypercase/go/walkthrough~sheets, which is not under walkthrough/",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if !markerStart.MatchString(tc.line) {
				t.Fatalf("markerStart doesn't match %q", tc.line)
			}
			got, err := parseMarker(tc.line)
			if tc.err != "" {
				if err == nil || err.Error() != tc.err {
					t.Errorf("got error %v, want %q", err, tc.err)
				}
				return
			}
			if err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(got, tc.want) {
				t.Errorf("got %+v, want %+v", got, tc.want)
			}
		})
	}
}
