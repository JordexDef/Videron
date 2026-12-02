package voicetranscribe

import (
	"context"
	"errors"
	"strings"
	"sync/atomic"
	"testing"
	"testing/synctest"
	"time"
)

type testStreamModel struct {
	recognizers, released, closed int
	onPush                        func()
}

func (m *testStreamModel) close() { m.closed++ }
func (m *testStreamModel) newRecognizer() (streamRecognizer, error) {
	m.recognizers++
	return &testStreamRecognizer{model: m}, nil
}

type testStreamRecognizer struct {
	model   *testStreamModel
	packets int
}

func (r *testStreamRecognizer) close() { r.model.released++ }
func (r *testStreamRecognizer) push(pcm []byte) (string, error) {
	r.packets++
	if r.model.onPush != nil {
		r.model.onPush()
	}
	if r.packets == 1 {
		return `{"partial":" one "}`, nil
	}
	return `{"text":"one two"}`, nil
}
func (r *testStreamRecognizer) finish() string { return `{"text":"three"}` }

func TestStreamKeepsOnlyModelBetweenRecordings(t *testing.T) {
	var e StreamEngine
	defer e.Reset()
	model := &testStreamModel{}
	loads := 0
	start := func(lang string) uint32 {
		t.Helper()
		id, err := e.start(context.Background(), lang, nil, func() (streamModel, error) {
			loads++
			return model, nil
		})
		if id == 0 || err != nil {
			t.Fatalf("start = %d, %v", id, err)
		}
		return id
	}
	id := start("en")
	if got, err := e.Push(id, "AAA="); err != nil || got != (StreamResult{Partial: "one"}) {
		t.Fatalf("partial = %+v, %v", got, err)
	}
	if got, err := e.Push(id, "AAA="); err != nil || got != (StreamResult{Text: "one two"}) {
		t.Fatalf("endpoint = %+v, %v", got, err)
	}
	if got, err := e.Finish(id); err != nil || got != (StreamResult{Text: "three"}) {
		t.Fatalf("flush = %+v, %v", got, err)
	}
	next := start("en")
	e.Cancel(id)
	if _, err := e.Push(id, "AAA="); !errors.Is(err, ErrCancelled) {
		t.Fatal("late packet accepted", err)
	}
	if got, err := e.Push(next, "AAA="); err != nil || got.Partial != "one" {
		t.Fatalf("new recording reused old state: %+v, %v", got, err)
	}
	e.Cancel(next)
	if loads != 1 || model.recognizers != 2 || model.released != 2 || model.closed != 0 {
		t.Fatalf("loads = %d, model = %+v", loads, model)
	}
	e.Reset()
	if model.closed != 1 {
		t.Fatal("acoustic model survived lock")
	}
}

func TestStreamCancelDuringLoad(t *testing.T) {
	var e StreamEngine
	entered, resume := make(chan struct{}), make(chan struct{})
	model := &testStreamModel{}
	done := make(chan error, 1)
	go func() {
		_, err := e.start(context.Background(), "en", nil, func() (streamModel, error) {
			close(entered)
			<-resume
			return model, nil
		})
		done <- err
	}()
	<-entered
	e.Reset()
	close(resume)
	if err := <-done; !errors.Is(err, ErrCancelled) || model.closed != 1 || model.recognizers != 0 {
		t.Fatalf("old session completed after lock: %+v, %v", model, err)
	}
}

func TestStreamIdleModelExpires(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		var e StreamEngine
		model := &testStreamModel{}
		id, err := e.start(context.Background(), "en", nil, func() (streamModel, error) { return model, nil })
		if err != nil {
			t.Fatal(err)
		}
		e.Cancel(id)
		time.Sleep(91 * time.Second)
		synctest.Wait()
		if model.closed != 1 || e.cached != nil {
			t.Fatal("idle engine retained native model", model)
		}
	})
}

func TestStreamRevocationSuppressesInFlightResult(t *testing.T) {
	var e StreamEngine
	var allowed atomic.Bool
	allowed.Store(true)
	model := &testStreamModel{onPush: func() { allowed.Store(false) }}
	id, err := e.start(context.Background(), "ru", allowed.Load, func() (streamModel, error) { return model, nil })
	if err != nil {
		t.Fatal(err)
	}
	for _, invalid := range []string{"", "@@@", "AA==", strings.Repeat("A", maxStreamChunk*2)} {
		if _, err := e.Push(id, invalid); !errors.Is(err, ErrAudio) {
			t.Fatal("accepted invalid audio", err)
		}
	}
	if got, err := e.Push(id, "AAA="); got != (StreamResult{}) || !errors.Is(err, ErrCancelled) {
		t.Fatalf("revoked session returned %+v, %v", got, err)
	}
	if model.closed != 1 || model.released != 1 || e.cached != nil {
		t.Fatal("revoked session retained state", model)
	}
}
