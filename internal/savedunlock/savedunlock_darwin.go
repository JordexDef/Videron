//go:build darwin && cgo

package savedunlock

/*
#cgo LDFLAGS: -framework CoreFoundation -framework Security
#include "keychain.h"
*/
import "C"

import (
	"sync"
	"unsafe"
)

const maxSecretSize = 4096

var keychainMu sync.Mutex

func Available() bool {
	keychainMu.Lock()
	defer keychainMu.Unlock()
	return C.videron_saved_keychain_available() == C.errSecSuccess
}

func Store(account string, secret []byte) error {
	if !validAccount(account) || len(secret) == 0 || len(secret) > maxSecretSize {
		return ErrFailed
	}
	id := []byte(account)
	keychainMu.Lock()
	defer keychainMu.Unlock()
	return keychainError(C.videron_saved_keychain_store((*C.char)(unsafe.Pointer(&id[0])), C.UInt32(len(id)),
		unsafe.Pointer(&secret[0]), C.UInt32(len(secret))))
}

func Load(account string) ([]byte, error) {
	if !validAccount(account) {
		return nil, ErrFailed
	}
	id := []byte(account)
	secret := make([]byte, maxSecretSize)
	var length C.UInt32
	keychainMu.Lock()
	result := C.videron_saved_keychain_load((*C.char)(unsafe.Pointer(&id[0])), C.UInt32(len(id)),
		unsafe.Pointer(&secret[0]), C.UInt32(len(secret)), &length)
	keychainMu.Unlock()
	if err := keychainError(result); err != nil {
		clear(secret)
		return nil, err
	}
	return secret[:length], nil
}

func Delete(account string) error {
	if !validAccount(account) {
		return ErrFailed
	}
	id := []byte(account)
	keychainMu.Lock()
	defer keychainMu.Unlock()
	result := C.videron_saved_keychain_delete((*C.char)(unsafe.Pointer(&id[0])), C.UInt32(len(id)))
	if result == C.errSecItemNotFound {
		return nil
	}
	return keychainError(result)
}

func keychainError(status C.OSStatus) error {
	switch status {
	case C.errSecSuccess:
		return nil
	case C.errSecItemNotFound:
		return ErrMissing
	case C.errSecNoDefaultKeychain, C.errSecNoSuchKeychain, C.errSecNotAvailable,
		C.errSecInteractionNotAllowed, C.errSecAuthFailed, C.errSecCSUnsigned:
		return ErrUnavailable
	default:
		return ErrFailed
	}
}
