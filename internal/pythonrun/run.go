package pythonrun

import (
	"bytes"
	"context"
	"errors"
	"io"
	"os"
	"os/exec"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode/utf8"

	"videron/internal/processtree"
)

const maxSource = 16 << 20

// One WebView update carries at most this much unread output. A noisy
// process may outlive its scrollback by hours and must still reach exit.
const maxPendingBytes = 64 << 10
const maxPendingChunks = 128
const maxInput = 64 << 10

type Event struct {
	ID   string `json:"id"`
	Kind string `json:"kind"`
	Text string `json:"text,omitempty"`
	Code int    `json:"code"`
}

type Manager struct {
	mu      sync.Mutex
	current *Run
}

type Run struct {
	manager *Manager
	id      string
	ctx     context.Context
	cancel  context.CancelFunc
	done    chan struct{}
	input   chan string

	mu           sync.Mutex
	pending      []outputChunk
	pendingBytes int
	truncated    bool
}

type outputChunk struct {
	kind string
	data bytes.Buffer
}

// Reserve while the caller still owns the unlocked library session. Start
// performs the slower interpreter lookup without holding the library mutex.
// The caller must follow a successful reservation with Start, even if revoked.
func (m *Manager) Reserve(ctx context.Context, id string) (*Run, error) {
	if id == "" || len(id) > 128 {
		return nil, errors.New("invalid-python-run")
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.current != nil {
		return nil, errors.New("python-busy")
	}
	ctx, cancel := context.WithCancel(ctx)
	r := &Run{manager: m, id: id, ctx: ctx, cancel: cancel, done: make(chan struct{}), input: make(chan string, 16)}
	m.current = r
	return r, nil
}

func (r *Run) release() {
	r.cancel()
	r.manager.mu.Lock()
	r.manager.current = nil
	close(r.done)
	r.manager.mu.Unlock()
}

func (r *Run) Start(source string, emit func(Event)) (err error) {
	defer func() {
		if err != nil {
			r.release()
		}
	}()
	if len(source) > maxSource {
		return errors.New("python-script-too-large")
	}
	path, err := interpreter(r.ctx)
	if err != nil {
		return err
	}
	dir, err := os.UserHomeDir()
	if err != nil {
		return err
	}
	cmd := exec.Command(path, "-B", "-u", "-X", "utf8", "-c", bootstrap, strconv.Itoa(len(source)))
	cmd.Dir = dir
	cmd.Env = append(os.Environ(), "PYTHONIOENCODING=utf-8")
	processtree.Configure(cmd)
	cmd.WaitDelay = 300 * time.Millisecond
	stdout := &streamWriter{run: r, kind: "stdout"}
	stderr := &streamWriter{run: r, kind: "stderr"}
	cmd.Stdout, cmd.Stderr = stdout, stderr
	stdin, err := cmd.StdinPipe()
	if err != nil {
		return err
	}
	if err = cmd.Start(); err != nil {
		stdin.Close()
		return err
	}
	closeTree, err := processtree.Own(cmd)
	if err != nil {
		stdin.Close()
		_ = cmd.Process.Kill()
		_ = cmd.Wait()
		return err
	}
	if err = r.ctx.Err(); err != nil {
		closeTree()
		stdin.Close()
		_ = cmd.Wait()
		return err
	}
	go r.feed(stdin, source)
	go r.monitor(cmd, stdout, stderr, closeTree, emit)
	return nil
}

func (r *Run) feed(stdin io.WriteCloser, source string) {
	defer stdin.Close()
	if _, err := io.WriteString(stdin, source); err != nil {
		return
	}
	source = ""
	for {
		select {
		case <-r.ctx.Done():
			return
		case line := <-r.input:
			if _, err := io.WriteString(stdin, line+"\n"); err != nil {
				return
			}
		}
	}
}

func (m *Manager) Input(id, line string) error {
	if len(line) > maxInput {
		return errors.New("python-input-too-large")
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	r := m.current
	if r == nil || r.id != id || r.ctx.Err() != nil {
		return errors.New("python-not-running")
	}
	select {
	case r.input <- line:
		return nil
	default:
		return errors.New("python-input-busy")
	}
}

func (m *Manager) Stop(id string) {
	m.mu.Lock()
	r := m.current
	if r == nil || r.id != id {
		m.mu.Unlock()
		return
	}
	r.cancel()
	m.mu.Unlock()
	<-r.done
}

func (m *Manager) Reset() {
	m.mu.Lock()
	r := m.current
	if r != nil {
		r.cancel()
	}
	m.mu.Unlock()
	if r != nil {
		<-r.done
	}
}

func (r *Run) monitor(cmd *exec.Cmd, stdout, stderr *streamWriter, closeTree func(), emit func(Event)) {
	tick := time.NewTicker(40 * time.Millisecond)
	defer tick.Stop()
	finished := make(chan error, 1)
	go func() { finished <- cmd.Wait() }()
	cancelled := r.ctx.Done()
	stop := sync.OnceFunc(closeTree)
	for {
		select {
		case <-cancelled:
			stop()
			cancelled = nil
		case <-tick.C:
			r.flush(emit)
		case <-finished:
			stop()
			stdout.finish()
			stderr.finish()
			r.flush(emit)
			kind := "exit"
			if r.ctx.Err() != nil {
				kind = "stopped"
			}
			r.release()
			emit(Event{ID: r.id, Kind: kind, Code: cmd.ProcessState.ExitCode()})
			return
		}
	}
}

// Batch writes across event-loop turns and keep split UTF-8 characters intact.
// os/exec serializes writes to each individual stream before Wait returns.
type streamWriter struct {
	run  *Run
	kind string
	tail []byte
}

func (s *streamWriter) Write(data []byte) (int, error) {
	n := len(data)
	if len(s.tail) > 0 {
		data = append(s.tail, data...)
		s.tail = nil
	}
	end := len(data)
	if end > 0 {
		last := end - 1
		for last > 0 && end-last < utf8.UTFMax && !utf8.RuneStart(data[last]) {
			last--
		}
		if !utf8.FullRune(data[last:]) {
			s.tail = append([]byte(nil), data[last:]...)
			end = last
		}
	}
	s.run.appendOutput(s.kind, data[:end])
	return n, nil
}

func (s *streamWriter) finish() {
	if len(s.tail) > 0 {
		s.run.appendOutput(s.kind, s.tail)
	}
}

func (r *Run) appendOutput(kind string, p []byte) {
	if len(p) == 0 {
		return
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	if len(p) > maxPendingBytes {
		p = p[trimPoint(p, len(p)-maxPendingBytes):]
		r.truncated = true
	}
	for r.pendingBytes+len(p) > maxPendingBytes {
		excess := r.pendingBytes + len(p) - maxPendingBytes
		first := &r.pending[0].data
		if excess < first.Len() {
			r.pendingBytes -= len(first.Next(trimPoint(first.Bytes(), excess)))
			r.truncated = true
			if first.Len() > 0 {
				break
			}
		}
		r.dropFirst()
	}
	if len(p) == 0 {
		return
	}
	if len(r.pending) == 0 || r.pending[len(r.pending)-1].kind != kind {
		if len(r.pending) == maxPendingChunks {
			r.dropFirst()
		}
		r.pending = append(r.pending, outputChunk{kind: kind})
	}
	r.pending[len(r.pending)-1].data.Write(p)
	r.pendingBytes += len(p)
}

// Keep the first retained character intact when dropping an old prefix.
func trimPoint(b []byte, n int) int {
	for n < len(b) && !utf8.RuneStart(b[n]) {
		n++
	}
	return n
}

func (r *Run) dropFirst() {
	r.pendingBytes -= r.pending[0].data.Len()
	r.pending[0] = outputChunk{}
	r.pending = r.pending[1:]
	r.truncated = true
}

func (r *Run) flush(emit func(Event)) {
	r.mu.Lock()
	chunks, truncated := r.pending, r.truncated
	r.pending = nil
	r.pendingBytes = 0
	r.truncated = false
	r.mu.Unlock()
	if truncated {
		emit(Event{ID: r.id, Kind: "truncated"})
	}
	for _, chunk := range chunks {
		emit(Event{ID: r.id, Kind: chunk.kind, Text: strings.ToValidUTF8(chunk.data.String(), "�")})
	}
}
