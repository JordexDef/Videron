package voicetranscribe

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"strings"
	"sync"
	"time"
)

// Text is a newly committed utterance. Partial replaces the previous hypothesis.
type StreamResult struct {
	Text    string `json:"text"`
	Partial string `json:"partial"`
}

type streamModel interface {
	newRecognizer() (streamRecognizer, error)
	close()
}

type streamRecognizer interface {
	push([]byte) (string, error)
	finish() string
	close()
}

type streamSession struct {
	id       uint32
	language string
	ctx      context.Context
	allowed  func() bool
	model    streamModel
	rec      streamRecognizer
}

// StreamEngine owns one live decoder and briefly retains only its acoustic
// model between recordings. No captured audio or previous transcript is cached.
type StreamEngine struct {
	mu       sync.Mutex
	loading  sync.Mutex
	nextID   uint32
	active   *streamSession
	cached   streamModel
	language string
	expiry   *time.Timer
}

func (e *StreamEngine) Start(ctx context.Context, language string, allowed func() bool) (uint32, error) {
	return e.start(ctx, language, allowed, func() (streamModel, error) {
		cache, err := cacheDir()
		if err != nil {
			return nil, err
		}
		lib, path, err := streamingPaths(cache, language)
		if err != nil {
			return nil, err
		}
		return openStreamModel(lib, path)
	})
}

func (e *StreamEngine) start(ctx context.Context, language string, allowed func() bool, load func() (streamModel, error)) (uint32, error) {
	e.mu.Lock()
	if cancelled(ctx, allowed) {
		e.mu.Unlock()
		return 0, ErrCancelled
	}
	if e.active != nil {
		e.mu.Unlock()
		return 0, ErrBusy
	}
	e.nextID++
	if e.nextID == 0 {
		e.nextID++
	}
	s := &streamSession{id: e.nextID, language: language, ctx: ctx, allowed: allowed}
	e.active = s
	model, cachedLanguage := e.takeCachedLocked()
	e.mu.Unlock()

	// Loading takes longer than decoding a chunk. A lock event can revoke the
	// reservation immediately, even while the native loader is still running.
	e.loading.Lock()
	defer e.loading.Unlock()
	if model != nil && cachedLanguage != language {
		model.close()
		model = nil
	}
	var rec streamRecognizer
	var err error
	e.mu.Lock()
	valid := e.active == s && !cancelled(ctx, allowed)
	e.mu.Unlock()
	if !valid {
		err = ErrCancelled
	} else {
		if model == nil {
			model, err = load()
		}
		if err == nil {
			e.mu.Lock()
			valid = e.active == s && !cancelled(ctx, allowed)
			e.mu.Unlock()
			if valid {
				rec, err = model.newRecognizer()
			} else {
				err = ErrCancelled
			}
		}
	}
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.active != s || cancelled(ctx, allowed) {
		err = ErrCancelled
	}
	if err != nil {
		if e.active == s {
			e.active = nil
		}
		if rec != nil {
			rec.close()
		}
		if model != nil {
			model.close()
		}
		return 0, err
	}
	s.model, s.rec = model, rec
	return s.id, nil
}

const maxStreamChunk = 4 * sampleRate * 2

func (e *StreamEngine) Push(id uint32, encoded string) (StreamResult, error) {
	if len(encoded) == 0 || len(encoded) > base64.StdEncoding.EncodedLen(maxStreamChunk) {
		return StreamResult{}, ErrAudio
	}
	pcm, err := base64.StdEncoding.DecodeString(encoded)
	if err != nil || len(pcm) == 0 || len(pcm)%2 != 0 || len(pcm) > maxStreamChunk {
		return StreamResult{}, ErrAudio
	}
	defer clear(pcm)
	return e.decode(id, pcm)
}

func (e *StreamEngine) Finish(id uint32) (StreamResult, error) {
	return e.decode(id, nil)
}

func (e *StreamEngine) decode(id uint32, pcm []byte) (StreamResult, error) {
	e.mu.Lock()
	defer e.mu.Unlock()
	s := e.active
	if s == nil || s.id != id || s.rec == nil {
		return StreamResult{}, ErrCancelled
	}
	if cancelled(s.ctx, s.allowed) {
		e.closeActiveLocked(false)
		return StreamResult{}, ErrCancelled
	}
	var raw string
	var err error
	if pcm == nil {
		raw = s.rec.finish()
	} else {
		raw, err = s.rec.push(pcm)
	}
	var result StreamResult
	if cancelled(s.ctx, s.allowed) {
		err = ErrCancelled
	} else if err == nil {
		if len(raw) > maxTextBytes || json.Unmarshal([]byte(raw), &result) != nil {
			err = ErrTranscribe
		}
	}
	if err != nil {
		e.closeActiveLocked(false)
		return StreamResult{}, err
	}
	if pcm == nil {
		e.closeActiveLocked(true)
	}
	result.Partial = strings.TrimSpace(result.Partial)
	result.Text = strings.TrimSpace(result.Text)
	return result, nil
}

func (e *StreamEngine) Cancel(id uint32) {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.active != nil && e.active.id == id {
		e.closeActiveLocked(!cancelled(e.active.ctx, e.active.allowed))
	}
}

func (e *StreamEngine) Reset() {
	e.mu.Lock()
	defer e.mu.Unlock()
	e.closeActiveLocked(false)
	if model, _ := e.takeCachedLocked(); model != nil {
		model.close()
	}
}

func (e *StreamEngine) takeCachedLocked() (streamModel, string) {
	if e.expiry != nil {
		e.expiry.Stop()
		e.expiry = nil
	}
	model, language := e.cached, e.language
	e.cached, e.language = nil, ""
	return model, language
}

func (e *StreamEngine) closeActiveLocked(reuse bool) {
	s := e.active
	e.active = nil
	if s == nil || s.rec == nil {
		return
	}
	s.rec.close()
	if !reuse {
		s.model.close()
		return
	}
	e.cached, e.language = s.model, s.language
	id := s.id
	e.expiry = time.AfterFunc(90*time.Second, func() {
		e.mu.Lock()
		defer e.mu.Unlock()
		if e.nextID == id && e.cached != nil {
			model, _ := e.takeCachedLocked()
			model.close()
		}
	})
}
