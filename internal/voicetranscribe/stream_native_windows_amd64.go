package voicetranscribe

import (
	"math"
	"path/filepath"
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows"
)

const nativeStreamAvailable = true

type windowsStreamModel struct {
	library                                                               windows.Handle
	handle                                                                uintptr
	freeModel, recognizer, freeRecognizer, accept, partial, result, final uintptr
}

type windowsStreamRecognizer struct {
	model  *windowsStreamModel
	handle uintptr
}

func openStreamModel(library, model string) (streamModel, error) {
	if !filepath.IsAbs(library) || !filepath.IsAbs(model) {
		return nil, ErrModel
	}
	h, err := windows.LoadLibraryEx(library, 0, windows.LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|windows.LOAD_LIBRARY_SEARCH_SYSTEM32)
	if err != nil {
		return nil, ErrUnavailable
	}
	m := &windowsStreamModel{library: h}
	var newModel, logLevel uintptr
	for name, out := range map[string]*uintptr{
		"vosk_model_new":                  &newModel,
		"vosk_model_free":                 &m.freeModel,
		"vosk_recognizer_new":             &m.recognizer,
		"vosk_recognizer_free":            &m.freeRecognizer,
		"vosk_recognizer_accept_waveform": &m.accept,
		"vosk_recognizer_result":          &m.result,
		"vosk_recognizer_partial_result":  &m.partial,
		"vosk_recognizer_final_result":    &m.final,
		"vosk_set_log_level":              &logLevel,
	} {
		*out, err = windows.GetProcAddress(h, name)
		if err != nil {
			m.close()
			return nil, ErrUnavailable
		}
	}
	path, err := streamModelPath(model)
	if err != nil {
		m.close()
		return nil, ErrModel
	}
	syscall.SyscallN(logLevel, ^uintptr(0))
	m.handle, _, _ = syscall.SyscallN(newModel, uintptr(unsafe.Pointer(path)))
	if m.handle == 0 {
		m.close()
		return nil, ErrModel
	}
	return m, nil
}

var streamWideToMultiByte = windows.NewLazySystemDLL("kernel32.dll").NewProc("WideCharToMultiByte")

// Upstream Vosk's Windows build opens model files through the narrow CRT API.
// On a Russian Windows session this expects CP1251 unless UTF-8 is enabled.
func streamModelPath(path string) (*byte, error) {
	if windows.GetACP() == 65001 {
		return windows.BytePtrFromString(path)
	}
	wide, err := windows.UTF16FromString(path)
	if err != nil {
		return nil, err
	}
	toANSI := func(s []uint16) *byte {
		out := make([]byte, len(s)*4)
		var substituted int32
		const noBestFit = 0x400
		n, _, _ := streamWideToMultiByte.Call(0, noBestFit, uintptr(unsafe.Pointer(&s[0])), uintptr(len(s)),
			uintptr(unsafe.Pointer(&out[0])), uintptr(len(out)), 0, uintptr(unsafe.Pointer(&substituted)))
		if substituted != 0 || n == 0 {
			return nil
		}
		return &out[0]
	}
	if p := toANSI(wide); p != nil {
		return p, nil
	}
	// A user's name may contain characters outside the active code page.
	// NTFS volumes with 8.3 names can still provide a representable alias.
	n, err := windows.GetShortPathName(&wide[0], nil, 0)
	if err == nil && n > 0 {
		short := make([]uint16, n)
		if used, err := windows.GetShortPathName(&wide[0], &short[0], n); err == nil && used < n {
			if p := toANSI(short[:used+1]); p != nil {
				return p, nil
			}
		}
	}
	return nil, ErrModel
}

func (m *windowsStreamModel) close() {
	if m.handle != 0 {
		syscall.SyscallN(m.freeModel, m.handle)
	}
	windows.FreeLibrary(m.library)
}

func (m *windowsStreamModel) newRecognizer() (streamRecognizer, error) {
	// SyscallN on Windows/amd64 copies the first four arguments to the
	// corresponding XMM registers, including the float sampling rate in XMM1.
	h, _, _ := syscall.SyscallN(m.recognizer, m.handle, uintptr(math.Float32bits(sampleRate)))
	if h == 0 {
		return nil, ErrTranscribe
	}
	return &windowsStreamRecognizer{model: m, handle: h}, nil
}

func (r *windowsStreamRecognizer) push(pcm []byte) (string, error) {
	end, _, _ := syscall.SyscallN(r.model.accept, r.handle, uintptr(unsafe.Pointer(&pcm[0])), uintptr(len(pcm)))
	switch int32(end) {
	case 0:
		return r.read(r.model.partial), nil
	case 1:
		return r.read(r.model.result), nil
	default:
		return "", ErrTranscribe
	}
}

func (r *windowsStreamRecognizer) read(proc uintptr) string {
	address, _, _ := syscall.SyscallN(proc, r.handle)
	// Vosk owns the UTF-8 string until the next call on this recognizer.
	return windows.BytePtrToString(*(**byte)(unsafe.Pointer(&address)))
}

func (r *windowsStreamRecognizer) finish() string { return r.read(r.model.final) }
func (r *windowsStreamRecognizer) close()         { syscall.SyscallN(r.model.freeRecognizer, r.handle) }
