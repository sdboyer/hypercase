package decl_test

import (
	"errors"
	"fmt"
	"testing"

	"github.com/sdboyer/hypercase/decl"
)

// TestInputFault: an InputFault gives its Err's text and unwraps to it,
// and one with no Err, or a nil one, says it gives no reason, and unwraps
// to nothing, where calling Err's Error would panic.
func TestInputFault(t *testing.T) {
	reason := errors.New("the view has no sheet/ tree")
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
