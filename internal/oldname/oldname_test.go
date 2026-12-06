package oldname_test

import (
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/oldname"
)

// TestRename: a name whose first element is the old name takes today's,
// archive.Perturbation, and any other name is left as it is, including one
// whose first element only starts with the old name, and a gaps line that
// starts with it.
func TestRename(t *testing.T) {
	for _, tt := range []struct{ in, want string }{
		{"transform", archive.Perturbation},
		{"transform/looped/in/sheet/A1", archive.Perturbation + "/looped/in/sheet/A1"},
		{"transform/looped echo The variant prints a1 six.", archive.Perturbation + "/looped echo The variant prints a1 six."},
		{"transforms/looped", "transforms/looped"},
		{"Transform/looped", "Transform/looped"},
		{"in/transform/x", "in/transform/x"},
		{archive.Perturbation + "/looped", archive.Perturbation + "/looped"},
		{"", ""},
	} {
		if got := oldname.Rename(tt.in); got != tt.want {
			t.Errorf("Rename(%q) = %q; want %q", tt.in, got, tt.want)
		}
	}
}
