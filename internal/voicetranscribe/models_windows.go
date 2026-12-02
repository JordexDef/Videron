package voicetranscribe

import (
	"io"
	"os"
	"path/filepath"
	"sync"
	"time"

	"golang.org/x/sys/windows"
)

type verifiedModel struct {
	file *os.File
	info os.FileInfo
	pin  asset
}

// Only the three pinned data models use this cache. Hold a non-writable,
// non-deletable Windows handle from the digest check until expiry. DLLs and
// executables still go through a fresh digest check before each launch.
type verifiedModels struct {
	mu         sync.Mutex
	byName     map[string]verifiedModel
	generation uint64
	expiry     *time.Timer
}

const modelIdleTime = time.Minute

func (v *verifiedModels) verifier() modelVerifier {
	v.mu.Lock()
	generation := v.generation
	v.mu.Unlock()
	return func(cache string, item recognitionModel) bool {
		path := filepath.Join(cache, item.filename)
		info, err := os.Lstat(path)
		if err != nil || !info.Mode().IsRegular() || info.Size() != item.size {
			return false
		}
		v.mu.Lock()
		if entry, ok := v.byName[item.filename]; ok && generation == v.generation &&
			entry.pin == item.asset && os.SameFile(info, entry.info) {
			v.touch()
			v.mu.Unlock()
			return true
		}
		v.mu.Unlock()

		name, err := windows.UTF16PtrFromString(path)
		if err != nil {
			return false
		}
		handle, err := windows.CreateFile(name, windows.GENERIC_READ, windows.FILE_SHARE_READ, nil,
			windows.OPEN_EXISTING, windows.FILE_FLAG_OPEN_REPARSE_POINT, 0)
		if err != nil {
			// A writer can make the read-only sharing guarantee unavailable.
			// In that case hash exactly as before without caching the result.
			return validFile(path, item.asset)
		}
		file := os.NewFile(uintptr(handle), path)
		opened, err := file.Stat()
		if err != nil || !opened.Mode().IsRegular() || opened.Size() != item.size ||
			!os.SameFile(info, opened) || !copyVerified(io.Discard, file, item.asset) {
			file.Close()
			return false
		}
		v.mu.Lock()
		defer v.mu.Unlock()
		if generation != v.generation {
			// A lock or shutdown arrived while the digest was being calculated.
			file.Close()
			return true
		}
		if v.byName == nil {
			v.byName = make(map[string]verifiedModel)
		}
		if old, ok := v.byName[item.filename]; ok {
			old.file.Close()
		}
		v.byName[item.filename] = verifiedModel{file, opened, item.asset}
		v.touch()
		return true
	}
}

// Called with mu held. A callback already dispatched before a new verification
// or cancellation must not close a newer batch of handles.
func (v *verifiedModels) touch() {
	if v.expiry != nil {
		v.expiry.Stop()
	}
	var timer *time.Timer
	timer = time.AfterFunc(modelIdleTime, func() {
		v.mu.Lock()
		defer v.mu.Unlock()
		if v.expiry == timer {
			v.closeFiles()
		}
	})
	v.expiry = timer
}

func (v *verifiedModels) closeFiles() {
	for _, entry := range v.byName {
		entry.file.Close()
	}
	v.byName = nil
	if v.expiry != nil {
		v.expiry.Stop()
		v.expiry = nil
	}
}

func (v *verifiedModels) release() {
	v.mu.Lock()
	defer v.mu.Unlock()
	v.generation++
	v.closeFiles()
}
