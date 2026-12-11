package pythonrun

import (
	"context"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"
	"unicode/utf8"
)

func start(t *testing.T, m *Manager, id, source string) <-chan Event {
	t.Helper()
	r, err := m.Reserve(context.Background(), id)
	if err != nil {
		t.Fatal(err)
	}
	events := make(chan Event, 128)
	if err = r.Start(source, func(e Event) { events <- e }); err != nil {
		if err.Error() == "python-not-found" {
			t.Skip("requires Python 3")
		}
		t.Fatal(err)
	}
	t.Cleanup(func() { m.Stop(id) })
	return events
}

func take(t *testing.T, events <-chan Event) Event {
	t.Helper()
	select {
	case e := <-events:
		return e
	case <-time.After(8 * time.Second):
		t.Fatal("timed out waiting for Python")
	}
	return Event{}
}

func TestInteractiveScript(t *testing.T) {
	var m Manager
	// This source is larger than a Windows command line. The final input()
	// also verifies there is no leftover delimiter from shipping the source.
	source := strings.Repeat("# long comment\n", 4000) + "import sys, os\nprint('Готово')\nanswer = input()\nprint('Ответ: ' + answer)\nprint('Предупреждение', file=sys.stderr)\nprint(os.path.abspath('.'))\nsys.exit(7)"
	events := start(t, &m, "first", source)
	if _, err := m.Reserve(context.Background(), "second"); err == nil {
		t.Fatal("accepted simultaneous run")
	}
	var stdout, stderr string
	for !strings.Contains(stdout, "Готово") {
		e := take(t, events)
		if e.Kind != "stdout" {
			t.Fatalf("expected prompt, got %+v", e)
		}
		stdout += e.Text
	}
	if err := m.Input("old", "stale"); err == nil {
		t.Fatal("wrong run accepted input")
	}
	if err := m.Input("first", "два 🌙"); err != nil {
		t.Fatal(err)
	}
	for {
		e := take(t, events)
		switch e.Kind {
		case "stdout":
			stdout += e.Text
		case "stderr":
			stderr += e.Text
		case "exit":
			home, _ := os.UserHomeDir()
			if e.Code != 7 || !strings.Contains(stdout, "Ответ: два 🌙") || !strings.Contains(stdout, home) || !strings.Contains(stderr, "Предупреждение") {
				t.Fatalf("exit %d, stdout %q stderr %q", e.Code, stdout, stderr)
			}
			return
		default:
			t.Fatal(e)
		}
	}
}

func TestStopCollectsChildAndReleasesNextRun(t *testing.T) {
	var m Manager
	dir := t.TempDir()
	trigger := strconv.Quote(filepath.Join(dir, "check"))
	marker := filepath.Join(dir, "still-running")
	child := "import time,os\nprint('child ready')\nfor _ in range(250):\n if os.path.exists(" + trigger + "):\n  open(" + strconv.Quote(marker) + ", 'w').close()\n  break\n time.sleep(.02)"
	source := "import sys,subprocess\nsubprocess.run([sys.executable,'-u','-c'," + strconv.Quote(child) + "])"
	events := start(t, &m, "with-child", source)
	var out string
	for !strings.Contains(out, "child ready") {
		e := take(t, events)
		if e.Kind != "stdout" {
			t.Fatal(e)
		}
		out += e.Text
	}
	m.Stop("with-child")
	if err := os.WriteFile(filepath.Join(dir, "check"), nil, 0600); err != nil {
		t.Fatal(err)
	}
	if e := take(t, events); e.Kind != "stopped" {
		t.Fatal(e)
	}
	events = start(t, &m, "next", "import time\ntime.sleep(.25)\nraise ValueError('Example')")
	var stderr string
	for {
		e := take(t, events)
		if e.Kind == "exit" {
			if e.Code == 0 || !strings.Contains(stderr, "raise ValueError('Example')") {
				t.Fatalf("wrong traceback %q", stderr)
			}
			break
		}
		stderr += e.Text
	}
	if _, err := os.Stat(marker); !os.IsNotExist(err) {
		t.Fatalf("child survived stop: %v", err)
	}
}

func TestBoundedOutputAndSplitCharacters(t *testing.T) {
	r := &Run{}
	s := &streamWriter{run: r, kind: "stdout"}
	const sample = "ю🌙字"
	for _, b := range []byte(sample) {
		s.Write([]byte{b})
	}
	s.finish()
	var got string
	r.flush(func(e Event) { got += e.Text })
	if !utf8.ValidString(got) || got != sample {
		t.Fatal(got)
	}
	r.appendOutput("stdout", []byte(strings.Repeat("字", maxPendingBytes)))
	for i := 0; i < maxPendingChunks/2+2; i++ {
		r.appendOutput("stderr", []byte("ю"))
		r.appendOutput("stdout", []byte("🌙"))
	}
	r.appendOutput("stdout", []byte("finished"))
	if r.pendingBytes > maxPendingBytes || len(r.pending) > maxPendingChunks {
		t.Fatal("unbounded pending output")
	}
	var tail strings.Builder
	var omitted int
	r.flush(func(e Event) {
		if e.Kind == "truncated" {
			omitted++
			return
		}
		tail.WriteString(e.Text)
	})
	if omitted != 1 || strings.ContainsRune(tail.String(), utf8.RuneError) || !strings.HasSuffix(tail.String(), "finished") {
		t.Fatal("incorrect retained output")
	}
	if r.pendingBytes != 0 || len(r.pending) != 0 || r.truncated {
		t.Fatal("flush retained previous batch")
	}
}

func TestNoisyScriptCompletesWithASlowTerminal(t *testing.T) {
	var m Manager
	r, err := m.Reserve(context.Background(), "noisy")
	if err != nil {
		t.Fatal(err)
	}
	marker := filepath.Join(t.TempDir(), "script-result")
	source := "import sys\nprint('READY')\ninput()\nsys.stdout.write('a'*2**22)\nopen(" + strconv.Quote(marker) + ",'w').write('work done')\nprint('FINAL MARKER')"
	events := make(chan Event, 16)
	blocked := make(chan struct{})
	resume := sync.OnceFunc(func() { close(blocked) })
	t.Cleanup(func() { resume(); m.Stop("noisy") })
	err = r.Start(source, func(e Event) {
		events <- e
		if e.Kind == "stdout" && strings.Contains(e.Text, "READY") {
			<-blocked
		}
	})
	if err != nil {
		if err.Error() == "python-not-found" {
			t.Skip("requires Python 3")
		}
		t.Fatal(err)
	}
	if e := take(t, events); e.Kind != "stdout" || !strings.Contains(e.Text, "READY") {
		t.Fatal(e)
	}
	if err = m.Input("noisy", "go"); err != nil {
		t.Fatal(err)
	}
	// Deliberately hold the terminal callback. The process must be able to
	// finish real work while Go retains only the newest unread output.
	deadline := time.Now().Add(8 * time.Second)
	for {
		if data, err := os.ReadFile(marker); err == nil && string(data) == "work done" {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("script did not finish its work after the noisy output")
		}
		time.Sleep(10 * time.Millisecond)
	}
	r.mu.Lock()
	bounded := r.pendingBytes <= maxPendingBytes && len(r.pending) <= maxPendingChunks && r.truncated
	r.mu.Unlock()
	if !bounded {
		t.Fatal("slow terminal did not retain a bounded tail")
	}
	resume()
	var tail strings.Builder
	var truncated bool
	for {
		e := take(t, events)
		switch e.Kind {
		case "stdout":
			tail.WriteString(e.Text)
		case "truncated":
			truncated = true
		case "exit":
			if e.Code != 0 || !truncated || !strings.Contains(tail.String(), "FINAL MARKER") {
				t.Fatalf("missing final output or nonzero exit (%d)", e.Code)
			}
			return
		default:
			t.Fatal(e.Kind)
		}
	}
}

func TestResetDuringStartup(t *testing.T) {
	var m Manager
	r, err := m.Reserve(context.Background(), "locking")
	if err != nil {
		t.Fatal(err)
	}
	done := make(chan struct{})
	go func() { m.Reset(); close(done) }()
	<-r.ctx.Done()
	if err = r.Start("print('must not run')", func(e Event) { t.Errorf("unexpected event %+v", e) }); err == nil {
		t.Fatal("ran after reset")
	}
	<-done
	r, err = m.Reserve(context.Background(), "next")
	if err != nil {
		t.Fatal(err)
	}
	if err = r.Start(strings.Repeat("a", maxSource+1), nil); err == nil || err.Error() != "python-script-too-large" {
		t.Fatal(err)
	}
}
