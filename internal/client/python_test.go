package client

import (
	"context"
	"errors"
	"testing"
	"time"

	"videron/internal/pythonrun"
)

func TestPythonTerminalRevokedOnSessionLock(t *testing.T) {
	a, _ := testStore(t)
	a.ctx = context.Background()
	events := make(chan pythonrun.Event, 8)
	a.hooks.Emit = func(_ context.Context, event string, args ...any) {
		if event == "videron:python-terminal" {
			events <- args[0].(pythonrun.Event)
		}
	}
	if err := a.StartPythonScript("one", "print('ready')\ninput()"); err != nil {
		if err.Error() == "python-not-found" {
			t.Skip("requires Python 3")
		}
		t.Fatal(err)
	}
	t.Cleanup(func() { a.StopPythonScript("one") })
	expect := func(kind string) {
		t.Helper()
		select {
		case e := <-events:
			if e.ID != "one" || e.Kind != kind {
				t.Fatalf("expected %s, got %+v", kind, e)
			}
		case <-time.After(5 * time.Second):
			t.Fatalf("no %s event", kind)
		}
	}
	expect("stdout")
	a.sessionLocked(a.ctx)
	expect("stopped")
	if err := a.WritePythonInput("one", "late"); err == nil {
		t.Fatal("locked terminal accepted input")
	}
	if err := a.StartPythonScript("two", "print('late')"); !errors.Is(err, errLocked) {
		t.Fatal(err)
	}
	if !a.ConsumeSessionLock() {
		t.Fatal("lock was not delivered")
	}
	a.LockSession("")
	if err := a.StartPythonScript("three", "print('after lock')"); !errors.Is(err, errLocked) {
		t.Fatalf("locked library accepted a launch: %v", err)
	}
}
