//go:build darwin && cgo

package desktop

/*
#cgo LDFLAGS: -framework AVFoundation -framework CoreMedia -framework Foundation
#include <stdlib.h>
#include "voice_capture_darwin.h"
*/
import "C"

import (
	"encoding/json"
	"strings"
	"sync"
	"time"
	"unsafe"
)

const microphoneSampleRate = int(C.VDMicrophoneSampleRate)

type NativeMicrophone struct {
	mu       sync.Mutex
	sequence uint32
	recorder unsafe.Pointer
	timeout  *time.Timer
	pcm      []byte
}

func NativeMicrophoneDevices() []MicrophoneDevice {
	data := C.videronMicrophoneDevices()
	if data == nil {
		return nil
	}
	defer C.free(unsafe.Pointer(data))
	var devices []MicrophoneDevice
	_ = json.Unmarshal([]byte(C.GoString(data)), &devices)
	return devices
}

func AuthorizeNativeMicrophone() error {
	if C.videronMicrophoneAuthorize() == 0 {
		return ErrMicrophonePermission
	}
	return nil
}

func (m *NativeMicrophone) Start(deviceID string, allowed func() bool) (MicrophoneSession, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if !allowed() {
		return MicrophoneSession{}, ErrMicrophoneCancelled
	}
	if m.recorder != nil {
		return MicrophoneSession{}, ErrMicrophoneBusy
	}
	if len(deviceID) > 512 || strings.ContainsRune(deviceID, 0) {
		return MicrophoneSession{}, ErrMicrophoneNotFound
	}
	preferred := C.CString(deviceID)
	defer C.free(unsafe.Pointer(preferred))
	var label *C.char
	var status C.int
	recorder := C.videronMicrophoneStart(preferred, &label, &status)
	if recorder == nil {
		switch status {
		case C.VDMicrophoneDenied:
			return MicrophoneSession{}, ErrMicrophonePermission
		case C.VDMicrophoneMissing:
			return MicrophoneSession{}, ErrMicrophoneNotFound
		default:
			return MicrophoneSession{}, ErrMicrophoneCapture
		}
	}
	defer C.free(unsafe.Pointer(label))
	if !allowed() {
		C.videronMicrophoneStop(recorder)
		return MicrophoneSession{}, ErrMicrophoneCancelled
	}
	m.sequence++
	if m.sequence == 0 {
		m.sequence++
	}
	id := m.sequence
	m.recorder = recorder
	// Match the native two-second buffer, including the final read on disconnect.
	m.pcm = make([]byte, microphoneSampleRate*2*2)
	// A recorder whose owning frontend vanished must not hold the device.
	m.timeout = time.AfterFunc(2*time.Second, func() { m.Stop(id) })
	return MicrophoneSession{ID: id, Label: C.GoString(label), SampleRate: microphoneSampleRate}, nil
}

func (m *NativeMicrophone) Read(id uint32) MicrophoneChunk {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.recorder == nil || id != m.sequence {
		return MicrophoneChunk{Ended: true}
	}
	if !m.timeout.Stop() {
		m.stop()
		return MicrophoneChunk{Ended: true}
	}
	m.timeout.Reset(2 * time.Second)
	var ended C.int
	n := C.videronMicrophoneRead(m.recorder, unsafe.Pointer(&m.pcm[0]), C.size_t(len(m.pcm)), &ended)
	chunk := MicrophoneChunk{Ended: ended != 0}
	if n > 0 {
		chunk.PCM = append([]byte(nil), m.pcm[:int(n)]...)
	}
	if chunk.Ended {
		m.stop()
	}
	return chunk
}

// Finish returns the last samples captured between UI polls. The returned
// slice belongs to the caller, so a later recording can never overwrite it.
func (m *NativeMicrophone) Finish(id uint32) MicrophoneChunk {
	m.mu.Lock()
	defer m.mu.Unlock()
	chunk := MicrophoneChunk{Ended: true}
	if m.recorder == nil || id != m.sequence {
		return chunk
	}
	m.timeout.Stop()
	n := C.videronMicrophoneFinish(m.recorder, unsafe.Pointer(&m.pcm[0]), C.size_t(len(m.pcm)))
	chunk.PCM = append([]byte(nil), m.pcm[:int(n)]...)
	m.recorder = nil
	clear(m.pcm)
	m.pcm = nil
	return chunk
}

func (m *NativeMicrophone) Stop(id uint32) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if id == m.sequence {
		m.stop()
	}
}

func (m *NativeMicrophone) Cancel() {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.stop()
}

func (m *NativeMicrophone) stop() {
	if m.recorder != nil {
		m.timeout.Stop()
		C.videronMicrophoneStop(m.recorder)
		m.recorder = nil
		clear(m.pcm)
		m.pcm = nil
	}
}
