package voicetranscribe

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/binary"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode/utf8"
)

var (
	ErrUnavailable = errors.New("VOICE_UNAVAILABLE")
	ErrBusy        = errors.New("VOICE_BUSY")
	ErrCancelled   = errors.New("VOICE_CANCELLED")
	ErrDownload    = errors.New("VOICE_DOWNLOAD")
	ErrModel       = errors.New("VOICE_MODEL")
	ErrAudio       = errors.New("VOICE_AUDIO")
	ErrTranscribe  = errors.New("VOICE_TRANSCRIBE")
	ErrLanguage    = errors.New("VOICE_LANGUAGE")
	ErrEmpty       = errors.New("VOICE_EMPTY")
)

const (
	sampleRate    = 16000
	wavHeaderSize = 44
	maxAudioBytes = wavHeaderSize + 60*sampleRate*2
	maxTextBytes  = 96 << 10
)

type Status struct {
	Ready         bool  `json:"ready"`
	Supported     bool  `json:"supported"`
	NeedsRuntime  bool  `json:"needsRuntime"`
	DownloadBytes int64 `json:"downloadBytes"`
}

type operation struct {
	cancel  context.CancelFunc
	preview bool
}

// Engine runs at most one download or recognition per desktop instance.
type Engine struct {
	mu     sync.Mutex
	active *operation
	models verifiedModels
}

func (e *Engine) Status(preset string) Status {
	check := e.models.verifier()
	cache, err := cacheDir()
	if err != nil || !supportedPlatform() {
		return Status{}
	}
	return statusAt(cache, preset, check)
}

type modelVerifier func(cache string, item recognitionModel) bool

func statusAt(cache, preset string, check modelVerifier) Status {
	status := Status{Supported: true}
	if runtimePath(cache) == "" {
		if !managedRuntime() {
			status.NeedsRuntime = true
			return status
		}
		status.DownloadBytes += runtimeAsset.size
	}
	for _, item := range requiredModels(preset) {
		if !check(cache, item) {
			status.DownloadBytes += item.size
		}
	}
	status.Ready = status.DownloadBytes == 0
	return status
}

func (e *Engine) begin(ctx context.Context, deadline time.Duration, preview bool) (context.Context, func(), error) {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.active != nil {
		return nil, nil, ErrBusy
	}
	ctx, cancel := context.WithTimeout(ctx, deadline)
	current := &operation{cancel: cancel, preview: preview}
	e.active = current
	return ctx, func() {
		e.mu.Lock()
		defer e.mu.Unlock()
		current.cancel()
		e.active = nil
	}, nil
}

func (e *Engine) Cancel() {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.active != nil {
		e.active.cancel()
	}
	e.models.release()
}

// A recording can finish while whisper is still generating a draft. Kill only
// that draft; a delayed stop request must leave model setup and final text alone.
func (e *Engine) CancelPreview() {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.active != nil && e.active.preview {
		e.active.cancel()
	}
}

func cancelled(ctx context.Context, allowed func() bool) bool {
	return ctx.Err() != nil || (allowed != nil && !allowed())
}

func (e *Engine) Prepare(parent context.Context, preset string, allowed func() bool) (Status, error) {
	check := e.models.verifier()
	ctx, finish, err := e.begin(parent, 20*time.Minute, false)
	if err != nil {
		return Status{}, err
	}
	defer finish()
	if cancelled(ctx, allowed) {
		return Status{}, ErrCancelled
	}
	status, err := prepare(ctx, preset, check)
	if cancelled(ctx, allowed) {
		return Status{}, ErrCancelled
	}
	return status, err
}

func prepare(ctx context.Context, preset string, check modelVerifier) (Status, error) {
	cache, err := cacheDir()
	if err != nil || !supportedPlatform() {
		return Status{}, ErrUnavailable
	}
	status := statusAt(cache, preset, check)
	if status.NeedsRuntime {
		return status, ErrUnavailable
	}
	if status.Ready {
		return status, nil
	}
	if err := os.MkdirAll(cache, 0700); err != nil {
		return Status{}, ErrDownload
	}
	if managedRuntime() && runtimePath(cache) == "" {
		if err := installRuntime(ctx, cache); err != nil {
			return Status{}, err
		}
	}
	for _, item := range requiredModels(preset) {
		path := filepath.Join(cache, item.filename)
		if check(cache, item) {
			continue
		}
		if err := installFile(ctx, path, func(dst io.Writer) error {
			return downloadAsset(ctx, item.url, item.asset, dst)
		}); err != nil {
			return Status{}, err
		}
	}
	status = statusAt(cache, preset, check)
	if !status.Ready {
		return status, ErrModel
	}
	return status, nil
}

func languageCode(input string) (string, error) {
	switch input {
	case "", "auto":
		return "auto", nil
	case "ru", "en":
		return input, nil
	default:
		return "", ErrLanguage
	}
}

func decodeAudio(encoded string) ([]byte, error) {
	if encoded == "" || len(encoded) > base64.StdEncoding.EncodedLen(maxAudioBytes) {
		return nil, ErrAudio
	}
	wav, err := base64.StdEncoding.Strict().DecodeString(encoded)
	if err != nil || !validWAV(wav) {
		return nil, ErrAudio
	}
	return wav, nil
}

func validWAV(wav []byte) bool {
	if len(wav) <= wavHeaderSize || len(wav) > maxAudioBytes || len(wav)%2 != 0 || string(wav[:4]) != "RIFF" ||
		string(wav[8:16]) != "WAVEfmt " || string(wav[36:40]) != "data" {
		return false
	}
	return binary.LittleEndian.Uint32(wav[4:8]) == uint32(len(wav)-8) &&
		binary.LittleEndian.Uint32(wav[16:20]) == 16 && binary.LittleEndian.Uint16(wav[20:22]) == 1 &&
		binary.LittleEndian.Uint16(wav[22:24]) == 1 && binary.LittleEndian.Uint32(wav[24:28]) == sampleRate &&
		binary.LittleEndian.Uint32(wav[28:32]) == 2*sampleRate && binary.LittleEndian.Uint16(wav[32:34]) == 2 &&
		binary.LittleEndian.Uint16(wav[34:36]) == 16 && binary.LittleEndian.Uint32(wav[40:44]) == uint32(len(wav)-wavHeaderSize)
}

func (e *Engine) Transcribe(parent context.Context, encoded, inputLanguage, preset string, preview bool, allowed func() bool) (string, error) {
	result, err := e.transcribe(parent, encoded, inputLanguage, preset, preview, allowed)
	return result.Text, err
}

type Transcript struct {
	Text     string `json:"text"`
	Language string `json:"language"`
}

func (e *Engine) PreviewLanguage(parent context.Context, encoded string, allowed func() bool) (Transcript, error) {
	return e.transcribe(parent, encoded, "auto", "fast", true, allowed)
}

func (e *Engine) transcribe(parent context.Context, encoded, inputLanguage, preset string, preview bool, allowed func() bool) (Transcript, error) {
	check := e.models.verifier()
	language, err := languageCode(inputLanguage)
	if err != nil {
		return Transcript{}, err
	}
	ctx, finish, err := e.begin(parent, 3*time.Minute, preview)
	if err != nil {
		return Transcript{}, err
	}
	defer finish()
	if cancelled(ctx, allowed) {
		return Transcript{}, ErrCancelled
	}
	wav, err := decodeAudio(encoded)
	if err != nil {
		return Transcript{}, err
	}
	defer clear(wav)
	cache, err := cacheDir()
	if err != nil || !supportedPlatform() {
		return Transcript{}, ErrUnavailable
	}
	// Use the smaller multilingual model while the user is still speaking.
	// The final phrase can spend longer on the larger model without delaying its preview.
	if preview {
		preset = "fast"
	}
	selected := selectModel(preset)
	executable, model := runtimePath(cache), filepath.Join(cache, selected.filename)
	activity := filepath.Join(cache, activityName)
	if executable == "" || !check(cache, selected) || !check(cache, activityModel) {
		return Transcript{}, ErrModel
	}
	if cancelled(ctx, allowed) {
		return Transcript{}, ErrCancelled
	}
	// With no reliable draft hint, auto-detection on the larger model can
	// cost more than transcribing the phrase. The fast model is already
	// installed for previews; let the full model decide ambiguous cases.
	if language == "auto" && preset != "fast" && len(wav)-wavHeaderSize >= 2*sampleRate*2 {
		fast := selectModel("fast")
		if check(cache, fast) {
			lang := detectPhraseLanguage(ctx, executable, filepath.Join(cache, fast.filename), wav)
			if lang != "" {
				language = lang
			}
			if cancelled(ctx, allowed) {
				return Transcript{}, ErrCancelled
			}
		}
	}
	text, err := recognize(ctx, executable, model, activity, language, wav, preview)
	if cancelled(ctx, allowed) {
		return Transcript{}, ErrCancelled
	}
	return text, err
}

type transcriptBuffer struct{ bytes.Buffer }

func (b *transcriptBuffer) Write(p []byte) (int, error) {
	if len(p) > maxTextBytes-b.Len() {
		return 0, ErrTranscribe
	}
	return b.Buffer.Write(p)
}

// Whisper's encoder consumes one context frame per 20 ms. Short live drafts
// benefit from a smaller minimum; retain the final decoder's tested context
// and its two seconds of padding for word endings and punctuation.
func voiceContext(samples int, preview bool) int {
	minimum := 480
	if preview {
		minimum = 320
	}
	return min(1500, max(minimum, (samples+319)/320+100))
}

func cliModelPath(model string) string {
	if managedRuntime() {
		// Pass an ASCII relative model filename to the Windows native CLI even
		// when the desktop user profile includes non-ASCII characters.
		return filepath.Join("..", filepath.Base(model))
	}
	return model
}

func runWhisper(ctx context.Context, executable string, wav []byte, stdout, stderr io.Writer, args []string) error {
	args = append(args, "--threads", strconv.Itoa(min(6, runtime.NumCPU(), runtime.GOMAXPROCS(0))),
		"--no-gpu", "--output-file", "voice", "--file", "-")
	cmd := exec.CommandContext(ctx, executable, args...)
	cmd.Dir = filepath.Dir(executable)
	setRuntimeProcessOptions(cmd)
	cmd.Stdin = bytes.NewReader(wav)
	cmd.Stdout, cmd.Stderr = stdout, stderr
	cmd.WaitDelay = 3 * time.Second
	return cmd.Run()
}

func detectPhraseLanguage(ctx context.Context, executable, model string, wav []byte) string {
	var diagnostic languageDiagnostic
	args := []string{"--model", cliModelPath(model), "--language", "auto", "--detect-language"}
	if runWhisper(ctx, executable, wav, io.Discard, &diagnostic, args) != nil {
		return ""
	}
	return diagnostic.hint(.94)
}

func recognize(ctx context.Context, executable, model, activity, language string, wav []byte, preview bool) (Transcript, error) {
	// With stdin, whisper-cli uses "-" as the default output basename and
	// disables its transcript callback. Provide an unused basename: the CLI
	// writes files only when an output-format flag is explicitly enabled.
	// Whisper otherwise encodes a full 30-second context for even a short phrase.
	audioContext := voiceContext((len(wav)-wavHeaderSize)/2, preview)
	args := []string{"--model", cliModelPath(model), "--language", language,
		"--vad", "--vad-model", cliModelPath(activity),
		"--audio-ctx", strconv.Itoa(audioContext), "--suppress-nst", "--no-fallback",
		"--no-timestamps"}
	detectLanguage := preview && language == "auto"
	if !detectLanguage {
		args = append(args, "--no-prints")
	}
	if preview {
		args = append(args, "--beam-size", "1", "--best-of", "1")
	}
	var result transcriptBuffer
	var stderr io.Writer = io.Discard
	var diagnostic languageDiagnostic
	if detectLanguage {
		stderr = &diagnostic
	}
	if err := runWhisper(ctx, executable, wav, &result, stderr, args); err != nil || !utf8.Valid(result.Bytes()) {
		return Transcript{}, ErrTranscribe
	}
	text := strings.TrimSpace(result.String())
	if text == "" || text == "[BLANK_AUDIO]" || preview && implausibleDraft(text, len(wav)-wavHeaderSize) {
		return Transcript{}, ErrEmpty
	}
	hint := diagnostic.hint(.95)
	if hint != "ru" && hint != "en" {
		hint = ""
	}
	return Transcript{Text: text, Language: hint}, nil
}

// Keep only enough local CLI diagnostics to read its language probability.
// Unknown formats and ambiguous results retain full auto detection.
type languageDiagnostic []byte

func (d *languageDiagnostic) Write(p []byte) (int, error) {
	const limit = 32 << 10
	*d = append(*d, p[:min(len(p), limit-len(*d))]...)
	return len(p), nil
}

func (d languageDiagnostic) hint(minConfidence float64) string {
	var hint string
	for line := range strings.Lines(string(d)) {
		detected, ok := strings.CutPrefix(strings.TrimSpace(line), "whisper_full_with_state: auto-detected language: ")
		if !ok {
			continue
		}
		code, probability, ok := strings.Cut(detected, " (p = ")
		value, end := strings.CutSuffix(probability, ")")
		confidence, err := strconv.ParseFloat(value, 64)
		if !ok || !end || err != nil || !(confidence >= minConfidence && confidence <= 1) ||
			len(code) < 2 || len(code) > 3 || strings.Trim(code, "abcdefghijklmnopqrstuvwxyz") != "" || (hint != "" && hint != code) {
			return ""
		}
		hint = code
	}
	return hint
}

// An incomplete syllable can send the greedy decoder into a repetition loop.
// Ignore such a draft and keep the last preview until more speech arrives.
// A deliberately generous limit leaves fast speech and the final pass intact.
func implausibleDraft(text string, pcmBytes int) bool {
	maxWords := 12 + 12*pcmBytes/(2*sampleRate)
	words := 0
	for range strings.FieldsSeq(text) {
		words++
		if words > maxWords {
			return true
		}
	}
	return false
}
