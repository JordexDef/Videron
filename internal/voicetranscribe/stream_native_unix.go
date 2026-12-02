//go:build (linux || darwin) && cgo

package voicetranscribe

/*
#cgo linux LDFLAGS: -ldl
#include <dlfcn.h>
#include <stdlib.h>

// Keep Vosk optional at build time. Its release library is installed with the
// model and owns every pointer except for the borrowed PCM argument.
typedef struct {
	void *library;
	void *model;
	void *(*recognizer)(void *, float);
	void (*free_model)(void *);
	void (*free_recognizer)(void *);
	int (*accept)(void *, const char *, int);
	const char *(*partial)(void *);
	const char *(*result)(void *);
	const char *(*final)(void *);
} stream_api;

static void stream_close(stream_api *api) {
	if (api->model) api->free_model(api->model);
	if (api->library) dlclose(api->library);
	free(api);
}

static stream_api *stream_open(const char *lib, const char *path, int *bad_model) {
	stream_api *api = calloc(1, sizeof(*api));
	if (!api) return NULL;
	api->library = dlopen(lib, RTLD_NOW | RTLD_LOCAL);
	if (!api->library) goto failed;
	void *(*new_model)(const char *) = dlsym(api->library, "vosk_model_new");
	void (*log_level)(int) = dlsym(api->library, "vosk_set_log_level");
	api->free_model = dlsym(api->library, "vosk_model_free");
	api->recognizer = dlsym(api->library, "vosk_recognizer_new");
	api->free_recognizer = dlsym(api->library, "vosk_recognizer_free");
	api->accept = dlsym(api->library, "vosk_recognizer_accept_waveform");
	api->partial = dlsym(api->library, "vosk_recognizer_partial_result");
	api->result = dlsym(api->library, "vosk_recognizer_result");
	api->final = dlsym(api->library, "vosk_recognizer_final_result");
	if (!new_model || !log_level || !api->free_model || !api->recognizer ||
	    !api->free_recognizer || !api->accept || !api->partial || !api->result || !api->final) goto failed;
	log_level(-1);
	api->model = new_model(path);
	if (api->model) return api;
	*bad_model = 1;
failed:
	stream_close(api);
	return NULL;
}

static void *stream_recognizer(stream_api *api, int rate) { return api->recognizer(api->model, (float)rate); }
static void stream_free_recognizer(stream_api *api, void *rec) { api->free_recognizer(rec); }
static const char *stream_push(stream_api *api, void *rec, const char *pcm, int size) {
	switch (api->accept(rec, pcm, size)) {
	case 1: return api->result(rec);
	case 0: return api->partial(rec);
	default: return NULL;
	}
}
static const char *stream_finish(stream_api *api, void *rec) { return api->final(rec); }
*/
import "C"

import (
	"path/filepath"
	"unsafe"
)

const nativeStreamAvailable = true

type unixStreamModel struct{ api *C.stream_api }
type unixStreamRecognizer struct {
	model  *unixStreamModel
	handle unsafe.Pointer
}

func openStreamModel(library, model string) (streamModel, error) {
	if !filepath.IsAbs(library) || !filepath.IsAbs(model) {
		return nil, ErrModel
	}
	lib, path := C.CString(library), C.CString(model)
	defer C.free(unsafe.Pointer(lib))
	defer C.free(unsafe.Pointer(path))
	var badModel C.int
	api := C.stream_open(lib, path, &badModel)
	if api == nil {
		if badModel != 0 {
			return nil, ErrModel
		}
		return nil, ErrUnavailable
	}
	return &unixStreamModel{api}, nil
}

func (m *unixStreamModel) newRecognizer() (streamRecognizer, error) {
	rec := C.stream_recognizer(m.api, sampleRate)
	if rec == nil {
		return nil, ErrTranscribe
	}
	return &unixStreamRecognizer{m, rec}, nil
}

func (m *unixStreamModel) close()      { C.stream_close(m.api) }
func (r *unixStreamRecognizer) close() { C.stream_free_recognizer(r.model.api, r.handle) }
func (r *unixStreamRecognizer) push(pcm []byte) (string, error) {
	text := C.stream_push(r.model.api, r.handle, (*C.char)(unsafe.Pointer(&pcm[0])), C.int(len(pcm)))
	if text == nil {
		return "", ErrTranscribe
	}
	return C.GoString(text), nil
}
func (r *unixStreamRecognizer) finish() string {
	return C.GoString(C.stream_finish(r.model.api, r.handle))
}
