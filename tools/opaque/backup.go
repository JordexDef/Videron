package main

// #include <stdint.h>
import "C"

import (
	"crypto/hpke"
	"crypto/mlkem"
	"unsafe"
)

// Match internal/backupvault.Public with Go's standard hybrid HPKE recipient.
// The bridge sees no workspace password, backup records or network traffic.
// The caller owns both buffers. The temporary seed is never retained.
//
//export VideronBackupRecipient
func VideronBackupRecipient(seed unsafe.Pointer, length C.size_t, out unsafe.Pointer, capacity C.size_t) (result C.int) {
	if length != 32 || seed == nil || out == nil {
		return 0
	}
	defer func() {
		if recover() != nil {
			result = 0
		}
	}()
	material := C.GoBytes(seed, C.int(length))
	defer clear(material)
	recipient, err := hpke.MLKEM768X25519().NewPrivateKey(material)
	if err != nil {
		return 0
	}
	public := recipient.PublicKey().Bytes()
	if C.size_t(len(public)) != capacity {
		return 0
	}
	copy(unsafe.Slice((*byte)(out), len(public)), public)
	return 1
}

// VideronOpenBackupKey unwraps only the one-time frame key. The caller has
// already checked the v1 header, including the workspace salt. HPKE binds
// those bytes (magic, salt, previous lineage) to this wrapped key.
//
//export VideronOpenBackupKey
func VideronOpenBackupKey(seed unsafe.Pointer, length C.size_t, header unsafe.Pointer, size C.size_t, out unsafe.Pointer, capacity C.size_t) (result C.int) {
	const info = 8 + 16 + 64
	const headerSize = info + mlkem.CiphertextSize768 + 32 + 32 + 16
	if length != 32 || size != headerSize || capacity != 32 || seed == nil || header == nil || out == nil {
		return 0
	}
	defer func() {
		if recover() != nil {
			result = 0
		}
	}()
	material := C.GoBytes(seed, C.int(length))
	defer clear(material)
	recipient, err := hpke.MLKEM768X25519().NewPrivateKey(material)
	if err != nil {
		return 0
	}
	h := C.GoBytes(header, C.int(size))
	key, err := hpke.Open(recipient, hpke.HKDFSHA256(), hpke.AES256GCM(), h[:info], h[info:])
	defer clear(key)
	if err != nil || len(key) != 32 {
		return 0
	}
	copy(unsafe.Slice((*byte)(out), len(key)), key)
	return 1
}
