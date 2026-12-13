// Package savedunlock stores derived Videron unlock keys in the operating
// system's per-user credential store.
package savedunlock

import "errors"

var (
	ErrUnavailable = errors.New("VD_SAVED_UNLOCK_UNAVAILABLE")
	ErrMissing     = errors.New("VD_SAVED_UNLOCK_MISSING")
	ErrFailed      = errors.New("VD_SAVED_UNLOCK_FAILED")
)

// Accept only an opaque identifier so vault paths and note IDs cannot become
// visible in Keychain Access.
func validAccount(account string) bool {
	if len(account) != 64 {
		return false
	}
	for _, c := range account {
		if !(c >= '0' && c <= '9' || c >= 'a' && c <= 'f') {
			return false
		}
	}
	return true
}
