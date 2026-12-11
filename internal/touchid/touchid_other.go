//go:build !darwin

package touchid

import "context"

func Available() bool            { return false }
func Exists(string, string) bool { return false }
func Store(context.Context, string, string, []byte) error {
	return ErrUnavailable
}
func Load(context.Context, string, string) ([]byte, error) {
	return nil, ErrUnavailable
}
func Delete(string, string) error { return nil }
