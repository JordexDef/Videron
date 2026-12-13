//go:build !darwin || !cgo

package savedunlock

import (
	"errors"
	"testing"
)

func TestUnsupportedCredentialStoreNeverSavesPlaintext(t *testing.T) {
	const account = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
	if Available() {
		t.Fatal("an unsupported platform reported a saved record")
	}
	if err := Store(account, []byte("only a test key")); !errors.Is(err, ErrUnavailable) {
		t.Fatal("an unsupported platform accepted a key for storage", err)
	}
	if material, err := Load(account); material != nil || !errors.Is(err, ErrUnavailable) {
		t.Fatal("an unsupported platform provided unlock material", err)
	}
	if err := Delete(account); !errors.Is(err, ErrUnavailable) {
		t.Fatal("an unsupported platform reported deleting a record", err)
	}
}

func TestCredentialAccountMustBeOpaque(t *testing.T) {
	const valid = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
	if !validAccount(valid) {
		t.Fatal("opaque keychain account rejected")
	}
	for _, invalid := range []string{"", "folder\x00/Users/me", valid[1:], "G" + valid[1:]} {
		if validAccount(invalid) {
			t.Fatalf("invalid keychain account accepted: %q", invalid)
		}
	}
}
