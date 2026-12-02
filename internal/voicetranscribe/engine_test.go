package voicetranscribe

import (
	"archive/zip"
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"
)

func TestAutomaticLanguageHint(t *testing.T) {
	const prefix = "whisper_full_with_state: auto-detected language: "
	for _, tc := range []struct{ line, want string }{
		{prefix + "ru (p = 0.995434)\n", "ru"},
		{prefix + "en (p = 0.978111)\r\n", "en"},
		{prefix + "en (p = 0.89)", ""},
		{prefix + "en (p = NaN)", ""},
		{prefix + "es (p = 0.99)", "es"},
		{prefix + "en (p = 0.98)\n" + prefix + "ru (p = 0.99)", ""},
		{"unrecognized runtime diagnostic", ""},
	} {
		var log languageDiagnostic
		middle := len(tc.line) / 2
		log.Write([]byte(tc.line[:middle]))
		log.Write([]byte(tc.line[middle:]))
		if got := log.hint(.95); got != tc.want {
			t.Errorf("%q: got %q, want %q", tc.line, got, tc.want)
		}
	}
}

func sampleWAV(samples []byte) []byte {
	out := make([]byte, wavHeaderSize+len(samples))
	copy(out, "RIFF")
	binary.LittleEndian.PutUint32(out[4:], uint32(len(out)-8))
	copy(out[8:], "WAVEfmt ")
	binary.LittleEndian.PutUint32(out[16:], 16)
	binary.LittleEndian.PutUint16(out[20:], 1)
	binary.LittleEndian.PutUint16(out[22:], 1)
	binary.LittleEndian.PutUint32(out[24:], sampleRate)
	binary.LittleEndian.PutUint32(out[28:], sampleRate*2)
	binary.LittleEndian.PutUint16(out[32:], 2)
	binary.LittleEndian.PutUint16(out[34:], 16)
	copy(out[36:], "data")
	binary.LittleEndian.PutUint32(out[40:], uint32(len(samples)))
	copy(out[wavHeaderSize:], samples)
	return out
}

func TestAudioRequiresBoundedMonoPCM(t *testing.T) {
	wav := sampleWAV([]byte{0, 0, 30, 17})
	got, err := decodeAudio(base64.StdEncoding.EncodeToString(wav))
	if err != nil || !bytes.Equal(got, wav) {
		t.Fatalf("recognized protocol audio incorrectly: %v", err)
	}
	for _, wav := range [][]byte{wav[:10], wav[:wavHeaderSize], append(append([]byte{}, wav...), 0, 0), sampleWAV(make([]byte, maxAudioBytes))} {
		if _, err := decodeAudio(base64.StdEncoding.EncodeToString(wav)); !errors.Is(err, ErrAudio) {
			t.Fatalf("accepted unexpected audio of length %d: %v", len(wav), err)
		}
	}
	binary.LittleEndian.PutUint16(wav[22:], 2)
	if validWAV(wav) {
		t.Fatal("accepted stereo instead of mono")
	}
}

func TestOnlyPinnedRuntimeFilesArePublished(t *testing.T) {
	var data bytes.Buffer
	archive := zip.NewWriter(&data)
	for _, filename := range []string{"Release/recognizer.exe", "Release/extras.dll"} {
		w, err := archive.Create(filename)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := w.Write([]byte("fixture")); err != nil {
			t.Fatal(err)
		}
	}
	if err := archive.Close(); err != nil {
		t.Fatal(err)
	}
	digest := sha256.Sum256([]byte("fixture"))
	dir := filepath.Join(t.TempDir(), "engine")
	files := map[string]asset{"recognizer.exe": {7, hex.EncodeToString(digest[:])}}
	if err := installArchive(context.Background(), dir, data.Bytes(), files); err != nil {
		t.Fatal(err)
	}
	entries, err := os.ReadDir(dir)
	if err != nil || len(entries) != 1 || entries[0].Name() != "recognizer.exe" {
		t.Fatalf("unexpected files published: %v, %v", entries, err)
	}
	files["recognizer.exe"] = asset{7, strings.Repeat("0", 64)}
	if err := installArchive(context.Background(), dir, data.Bytes(), files); !errors.Is(err, ErrDownload) {
		t.Fatalf("incorrect digest accepted: %v", err)
	}
	got, err := os.ReadFile(filepath.Join(dir, "recognizer.exe"))
	if err != nil || string(got) != "fixture" {
		t.Fatalf("last complete asset changed: %q, %v", got, err)
	}
}

func TestOperationRemainsExclusiveUntilCancelledChildReleases(t *testing.T) {
	var e Engine
	ctx, finish, err := e.begin(context.Background(), time.Minute, false)
	if err != nil {
		t.Fatal(err)
	}
	e.Cancel()
	if ctx.Err() == nil {
		t.Fatal("the running operation was not cancelled")
	}
	if _, _, err := e.begin(context.Background(), time.Minute, false); !errors.Is(err, ErrBusy) {
		t.Fatalf("another operation started before the cancelled one released: %v", err)
	}
	finish()
	if _, err := e.Prepare(context.Background(), "fast", func() bool { return false }); !errors.Is(err, ErrCancelled) {
		t.Fatalf("revoked operation attempted setup: %v", err)
	}
}

func TestCancelPreviewLeavesFinalAndSetupRunning(t *testing.T) {
	var e Engine
	draft, finishDraft, err := e.begin(context.Background(), time.Minute, true)
	if err != nil {
		t.Fatal(err)
	}
	e.CancelPreview()
	if !errors.Is(draft.Err(), context.Canceled) {
		t.Fatal("draft is still running")
	}
	if _, _, err := e.begin(context.Background(), time.Minute, false); !errors.Is(err, ErrBusy) {
		t.Fatal("final started before the cancelled draft released its process")
	}
	finishDraft()
	final, finishFinal, err := e.begin(context.Background(), time.Minute, false)
	if err != nil {
		t.Fatal(err)
	}
	defer finishFinal()
	e.CancelPreview()
	if final.Err() != nil {
		t.Fatal("delayed preview cancellation interrupted a final operation")
	}
}

func TestVoiceContextBounds(t *testing.T) {
	for _, tc := range []struct{ samples, draft, final int }{
		{sampleRate, 320, 480},
		{sampleRate * 4, 320, 480},
		{sampleRate * 10, 600, 600},
		{sampleRate * 60, 1500, 1500},
	} {
		if gotDraft, gotFinal := voiceContext(tc.samples, true), voiceContext(tc.samples, false); gotDraft != tc.draft || gotFinal != tc.final {
			t.Errorf("%d samples: got draft %d final %d, want draft %d final %d", tc.samples, gotDraft, gotFinal, tc.draft, tc.final)
		}
	}
}

func TestLoopingDraft(t *testing.T) {
	if !implausibleDraft(strings.Repeat("в пятницу ", 40), 2*sampleRate) {
		t.Fatal("accepted a repeating draft from one second of speech")
	}
	if implausibleDraft("в пятницу в половине седьмого", 2*sampleRate) {
		t.Fatal("rejected a short spoken sentence")
	}
}

// The integration fixture is kept outside version control. Set its directory
// to exercise the real pinned Microsoft Windows recognizer and multilingual model.
func TestWindowsVoiceFixture(t *testing.T) {
	fixture := os.Getenv("VIDERON_VOICE_TEST_FIXTURE")
	if !managedRuntime() || fixture == "" {
		t.Skip("local Windows whisper.cpp fixture is optional")
	}
	t.Setenv("LocalAppData", t.TempDir())
	cache, err := cacheDir()
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Minute)
	defer cancel()
	var engine Engine
	if os.Getenv("VIDERON_VOICE_TEST_DOWNLOAD") == "" {
		if err := os.MkdirAll(cache, 0700); err != nil {
			t.Fatal(err)
		}
		archive, err := os.ReadFile(filepath.Join(fixture, "whisper.zip"))
		if err != nil || !copyVerified(io.Discard, bytes.NewReader(archive), runtimeAsset) {
			t.Fatalf("fixture engine archive is invalid: %v", err)
		}
		if err := installArchive(ctx, filepath.Join(cache, runtimeDirectory), archive, runtimeFiles); err != nil {
			t.Fatal(err)
		}
		for _, name := range []string{modelName, activityName} {
			model, err := os.ReadFile(filepath.Join(fixture, name))
			if err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(cache, name), model, 0600); err != nil {
				t.Fatal(err)
			}
		}
	}
	status, err := engine.Prepare(ctx, "fast", nil)
	if err != nil || !status.Ready {
		t.Fatalf("%s/%s engine unavailable: %#v, %v", runtime.GOOS, runtime.GOARCH, status, err)
	}
	for _, tc := range []struct{ file, lang, phrase string }{
		{"jfk.wav", "en", "my fellow americans"},
		{"ru-synthetic.wav", "ru", "быструю заметку"},
	} {
		t.Run(tc.lang, func(t *testing.T) {
			wav, err := os.ReadFile(filepath.Join(fixture, tc.file))
			if err != nil {
				t.Fatal(err)
			}
			// Only a data chunk is passed to the bridge. RIFF metadata from a
			// fixture recorder does not appear in the composer-generated WAV.
			for at := 12; at+8 < len(wav); {
				n := int(binary.LittleEndian.Uint32(wav[at+4:]))
				if n > len(wav)-at-8 {
					t.Fatal("invalid WAV fixture chunk")
				}
				if string(wav[at:at+4]) == "data" {
					wav = sampleWAV(wav[at+8 : at+8+n])
					break
				}
				at += 8 + n + n%2
			}
			text, err := engine.Transcribe(ctx, base64.StdEncoding.EncodeToString(wav), tc.lang, "fast", false, nil)
			if err != nil || !strings.Contains(strings.ToLower(text), tc.phrase) {
				t.Fatalf("fixture transcript = %q, error = %v", text, err)
			}
			t.Log(text)
			if tc.lang == "ru" {
				draft, err := engine.PreviewLanguage(ctx, base64.StdEncoding.EncodeToString(wav), nil)
				if err != nil || draft.Language != "ru" || !strings.Contains(strings.ToLower(draft.Text), tc.phrase) {
					t.Fatalf("automatic draft = %+v, error = %v", draft, err)
				}
			}
		})
	}
	entries, err := os.ReadDir(filepath.Join(cache, runtimeDirectory))
	if err != nil || len(entries) != len(runtimeFiles) {
		t.Fatalf("transcription produced files: %v, %v", entries, err)
	}
	engine.Cancel()
	model, err := os.OpenFile(filepath.Join(cache, modelName), os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := model.Write([]byte{0, 0, 0, 0}); err != nil {
		model.Close()
		t.Fatal(err)
	}
	if err := model.Close(); err != nil {
		t.Fatal(err)
	}
	wav := base64.StdEncoding.EncodeToString(sampleWAV([]byte{0, 0, 17, 19}))
	if _, err := engine.Transcribe(ctx, wav, "en", "fast", false, nil); !errors.Is(err, ErrModel) {
		t.Fatalf("recognition accepted a changed same-size model: %v", err)
	}
}
