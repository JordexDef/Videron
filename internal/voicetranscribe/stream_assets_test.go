package voicetranscribe

import (
	"archive/zip"
	"bytes"
	"context"
	"crypto/sha256"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"sync/atomic"
	"testing"
)

func streamTestAsset(b []byte) asset {
	return asset{int64(len(b)), fmt.Sprintf("%x", sha256.Sum256(b))}
}

func streamTestArchive(t *testing.T, names ...string) []byte {
	t.Helper()
	var archive bytes.Buffer
	writer := zip.NewWriter(&archive)
	for _, name := range names {
		f, err := writer.Create(name)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := f.Write([]byte("speech")); err != nil {
			t.Fatal(err)
		}
	}
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	return archive.Bytes()
}

func TestStreamingPackInstallRepairAndOffline(t *testing.T) {
	b := streamTestArchive(t, "release/graph/state", "release/python-helper.py")
	var requests atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		requests.Add(1)
		_, _ = w.Write(b)
	}))
	defer server.Close()
	p := streamPack{"test-model", "release/", server.URL, streamTestAsset(b), map[string]asset{"graph/state": streamTestAsset([]byte("speech"))}}
	root := t.TempDir()
	t.Cleanup(releaseStreamVerification)
	ctx := context.Background()
	dest := filepath.Join(root, p.directory)
	if err := p.install(ctx, root); err != nil || !p.valid(dest) {
		t.Fatalf("first install: %v", err)
	}
	if _, err := os.Stat(filepath.Join(dest, "python-helper.py")); !os.IsNotExist(err) {
		t.Fatalf("unexpected helper: %v", err)
	}
	if err := os.WriteFile(filepath.Join(dest, "graph", "state"), []byte("broken"), 0600); err != nil {
		t.Fatal(err)
	}
	if p.valid(dest) || p.check(dest, streamVerification(true)) {
		t.Fatal("same-size corruption must be caught before a native load and shown as repairable")
	}
	if err := p.install(ctx, root); err != nil || !p.valid(dest) {
		t.Fatalf("repair: %v", err)
	}
	server.Close()
	if err := p.install(ctx, root); err != nil || requests.Load() != 2 {
		t.Fatalf("offline reuse, %d downloads: %v", requests.Load(), err)
	}
}

func TestStreamingPackRequiresCompletePinnedArchive(t *testing.T) {
	expected := streamTestAsset([]byte("speech"))
	for _, names := range [][]string{{"model/else"}, {"model/state", "model/state"}} {
		b := streamTestArchive(t, names...)
		r, err := zip.NewReader(bytes.NewReader(b), int64(len(b)))
		if err != nil {
			t.Fatal(err)
		}
		p := streamPack{prefix: "model/", files: map[string]asset{"state": expected}}
		if err := p.extract(context.Background(), r, t.TempDir()); err != ErrDownload {
			t.Fatalf("accepted %v: %v", names, err)
		}
	}
}

func TestStreamingStatusAndLoadDetectSameSizeChange(t *testing.T) {
	dir := t.TempDir()
	t.Cleanup(releaseStreamVerification)
	const filename = "state"
	path := filepath.Join(dir, filename)
	content := []byte("first")
	if err := os.WriteFile(path, content, 0600); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	item := recognitionModel{filename: filename, asset: streamTestAsset(content)}
	if !streamVerification(true)(dir, item) || !streamVerification(false)(dir, item) {
		t.Fatal("fresh verified resource must be usable")
	}
	if runtime.GOOS == "windows" {
		if err := os.WriteFile(path, []byte("other"), 0600); err == nil {
			t.Fatal("verified Windows handle permitted a concurrent write")
		}
		releaseStreamVerification()
	}
	if err := os.WriteFile(path, []byte("other"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Chtimes(path, info.ModTime(), info.ModTime()); err != nil {
		t.Fatal(err)
	}
	if streamVerification(true)(dir, item) || streamVerification(false)(dir, item) {
		t.Fatal("accepted different data after the mtime was restored")
	}
}

// Verify the real, downloaded upstream archives without requiring a network
// connection in the default suite or loading a foreign-platform library.
func TestStreamingReleaseAssets(t *testing.T) {
	dir := os.Getenv("VIDERON_STREAM_ARCHIVES")
	if dir == "" {
		t.Skip("set VIDERON_STREAM_ARCHIVES to a directory of original Vosk archives")
	}
	for _, pack := range []streamPack{streamMac, streamLinuxAMD, streamLinuxARM, streamWindows, streamRussian, streamEnglish} {
		t.Run(pack.directory, func(t *testing.T) {
			source, err := url.Parse(pack.url)
			if err != nil {
				t.Fatal(err)
			}
			file := filepath.Join(dir, filepath.Base(source.Path))
			if !validFile(file, pack.archive) {
				t.Fatal("upstream archive does not match the pinned release")
			}
			r, err := zip.OpenReader(file)
			if err != nil {
				t.Fatal(err)
			}
			defer r.Close()
			dest := filepath.Join(t.TempDir(), pack.directory)
			if err := pack.extract(context.Background(), &r.Reader, dest); err != nil || !pack.valid(dest) {
				t.Fatalf("release asset did not install: %v", err)
			}
		})
	}
}
