//go:build !darwin || !cgo

package savedunlock

func Available() bool             { return false }
func Store(string, []byte) error  { return ErrUnavailable }
func Load(string) ([]byte, error) { return nil, ErrUnavailable }
func Delete(string) error         { return ErrUnavailable }
