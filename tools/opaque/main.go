// The existing Videron Sync v1 registration profile has a 32-byte Argon2id
// output with Ristretto255/SHA512. Keep using the exact client library that
// created these records. This archive owns no sockets, files or credentials
// beyond one login attempt. Only an opaque handle crosses the ABI.
package main

// #include <stdint.h>
import "C"

import (
	"crypto"
	"runtime/cgo"
	"unsafe"

	"github.com/bytemare/ksf"
	"github.com/bytemare/opaque"
)

func main() {}

//export VideronOpaqueBegin
func VideronOpaqueBegin(password unsafe.Pointer, length C.size_t, out unsafe.Pointer, capacity C.size_t) (result C.uintptr_t) {
	if length == 0 || length > 1024 || password == nil || out == nil {
		return 0
	}

	var client *opaque.Client
	defer func() {
		if recover() != nil {
			result = 0
		}
		if result == 0 && client != nil {
			client.ClearState()
		}
	}()

	config := &opaque.Configuration{
		OPRF: opaque.RistrettoSha512, AKE: opaque.RistrettoSha512,
		KSF: ksf.Argon2id, KDF: crypto.SHA512, MAC: crypto.SHA512, Hash: crypto.SHA512,
		Context: []byte("Videron sync enrollment v1"),
	}
	var err error
	if client, err = config.Client(); err != nil {
		return 0
	}

	// GenerateKE1 clones the password into the client's ephemeral state.
	ke1, err := client.GenerateKE1(unsafe.Slice((*byte)(password), int(length)))
	if err != nil {
		return 0
	}
	first := ke1.Serialize()
	defer clear(first)
	if C.size_t(len(first)) != capacity {
		return 0
	}
	copy(unsafe.Slice((*byte)(out), len(first)), first)
	return C.uintptr_t(cgo.NewHandle(client))
}

//export VideronOpaqueFinish
func VideronOpaqueFinish(handle C.uintptr_t, response unsafe.Pointer, length C.size_t, pin unsafe.Pointer, out unsafe.Pointer, capacity C.size_t) (result C.int) {
	if handle == 0 || response == nil || length == 0 || length > 8192 || pin == nil || out == nil {
		return 0
	}
	// Never propagate parser or authentication failures over the C boundary.
	defer func() {
		if recover() != nil {
			result = 0
		}
	}()
	client := cgo.Handle(handle).Value().(*opaque.Client)
	reply := C.GoBytes(response, C.int(length))
	defer clear(reply)
	ke2, err := client.Deserialize.KE2(reply)
	if err != nil {
		return 0
	}
	options := &opaque.ClientOptions{KSFParameters: []uint64{3, 64 * 1024, 4}, KSFLength: 32}
	ke3, sessionKey, exportKey, err := client.GenerateKE3(ke2,
		[]byte("Videron sync client"), C.GoBytes(pin, 64), options)
	clear(sessionKey)
	clear(exportKey)
	if err != nil {
		return 0
	}
	last := ke3.Serialize()
	defer clear(last)
	if C.size_t(len(last)) != capacity {
		return 0
	}
	copy(unsafe.Slice((*byte)(out), len(last)), last)
	return 1
}

//export VideronOpaqueClose
func VideronOpaqueClose(handle C.uintptr_t) {
	h := cgo.Handle(handle)
	defer h.Delete()
	h.Value().(*opaque.Client).ClearState()
}
