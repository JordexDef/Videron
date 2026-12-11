// Package touchid stores local unlock credentials bound to one Mac's Secure Enclave.
package touchid

import "errors"

var (
	ErrUnavailable = errors.New("VD_TOUCH_ID_UNAVAILABLE")
	ErrMissing     = errors.New("VD_TOUCH_ID_MISSING")
	ErrCancelled   = errors.New("VD_TOUCH_ID_CANCELLED")
	ErrFailed      = errors.New("VD_TOUCH_ID_FAILED")
)
