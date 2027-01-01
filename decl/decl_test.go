package decl_test

import (
	"errors"
	"fmt"
	"testing"

	"github.com/sdboyer/hypercase/decl"
)

// TestInputFault: an InputFault gives its Err's text and unwraps to it,
// and one with no Err, or a nil one, says it gives no reason, and unwraps
// to nothing, where calling Err's Error would panic. One whose Err's text
// is empty, or only space, says it gives no reason too, so the note of a
// hypercase whose error is the fault doesn't end at "can't be judged:".
func TestInputFault(t *testing.T) {
	reason := errors.New("the view has no sheet/ tree")
	empty, space := errors.New(""), errors.New(" \n")
	var none *decl.InputFault
	for _, c := range []struct {
		name   string
		fault  *decl.InputFault
		text   string
		unwrap error
	}{
		{"a reason", &decl.InputFault{Err: reason}, "the view has no sheet/ tree", reason},
		{"no Err", &decl.InputFault{}, "no reason given", nil},
		{"a nil fault", none, "no reason given", nil},
		{"an empty reason", &decl.InputFault{Err: empty}, "no reason given", empty},
		{"a reason of only space", &decl.InputFault{Err: space}, "no reason given", space},
	} {
		if got := c.fault.Error(); got != c.text {
			t.Errorf("%s: Error() = %q, want %q", c.name, got, c.text)
		}
		if got := c.fault.Unwrap(); got != c.unwrap {
			t.Errorf("%s: Unwrap() = %v, want %v", c.name, got, c.unwrap)
		}
		var f *decl.InputFault
		if wrapped := fmt.Errorf("reading the view: %w", c.fault); !errors.As(wrapped, &f) || f != c.fault {
			t.Errorf("%s: errors.As finds %v in the wrapped fault, want the fault", c.name, f)
		}
	}
}
