package voicetranscribe

import (
	"archive/zip"
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"
)

type asset struct {
	size   int64
	sha256 string
}

const modelName = "ggml-base-q5_1.bin"
const modelSource = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/"
const activityName = "ggml-silero-v6.2.0.bin"
const activityURL = "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/" + activityName
const runtimeURL = "https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.3/whisper-bin-x64.zip"
const runtimeDirectory = "whisper-v1.8.3-x64"

// Pin the upstream release archive, the extracted runtime files, and the
// multilingual model. Each launch verifies the managed files it will use.
var modelAsset = asset{59707625, "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898"}
var smallModelAsset = asset{190085487, "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb"}
var activityAsset = asset{885098, "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987"}

type recognitionModel struct {
	filename string
	url      string
	asset
}

func selectModel(preset string) recognitionModel {
	if preset == "fast" {
		return recognitionModel{modelName, modelSource + modelName, modelAsset}
	}
	const small = "ggml-small-q5_1.bin"
	return recognitionModel{small, modelSource + small, smallModelAsset}
}

var activityModel = recognitionModel{activityName, activityURL, activityAsset}

func requiredModels(preset string) []recognitionModel {
	models := []recognitionModel{selectModel("fast"), activityModel}
	if preset != "fast" {
		models = append(models, selectModel(preset))
	}
	return models
}

var runtimeAsset = asset{3968674, "d824b1e37599f882b396e73f1ee0bfd5d0529f700314c48311dcbd00b803321d"}
var runtimeFiles = map[string]asset{
	"ggml-base.dll":   {536064, "61c9c57f49f380896ed54ed3f71735e10a2d986f482c2b0a55e72b47f731b193"},
	"ggml-cpu.dll":    {683008, "eb2f1d023e51c40b27463b5ab165600eb48cb60323740f400b1b62e1c8706c56"},
	"ggml.dll":        {67584, "bcfeaf6e5b59c315fc36e290715aa7a84b22461e968543c13dfcf57df7b1b81d"},
	"whisper-cli.exe": {480768, "0ff971e410240a0b97117432d771245698f376e06105c011959d2bfc4bb23311"},
	"whisper.dll":     {483840, "4037a6567fbb08fc7efda18e4d128a95df9c31ba171af20439d1a93b785d007e"},
}

func cacheDir() (string, error) {
	dir, err := os.UserCacheDir()
	if err != nil || !filepath.IsAbs(dir) {
		return "", ErrUnavailable
	}
	return filepath.Join(dir, "Videron", "Voice"), nil
}

func managedRuntime() bool { return runtime.GOOS == "windows" && runtime.GOARCH == "amd64" }

func supportedPlatform() bool {
	return managedRuntime() || (runtime.GOOS == "darwin" || runtime.GOOS == "linux") &&
		(runtime.GOARCH == "amd64" || runtime.GOARCH == "arm64")
}

func bundledRuntime() string {
	app, err := os.Executable()
	if err != nil {
		return ""
	}
	// Resolve aliases to the application before looking beside the installed copy.
	app, err = filepath.EvalSymlinks(app)
	if err != nil {
		return ""
	}
	dir := filepath.Dir(app)
	if runtime.GOOS == "darwin" {
		dir = filepath.Join(dir, "..", "Helpers")
	} else {
		dir = filepath.Join(dir, "videron-voice")
	}
	cli := filepath.Join(dir, "whisper-cli")
	if info, err := os.Lstat(cli); err == nil && info.Mode().IsRegular() && info.Mode().Perm()&0111 != 0 {
		return cli
	}
	return ""
}

func copyVerified(dst io.Writer, src io.Reader, expected asset) bool {
	hash := sha256.New()
	n, err := io.Copy(io.MultiWriter(dst, hash), io.LimitReader(src, expected.size+1))
	return err == nil && n == expected.size && hex.EncodeToString(hash.Sum(nil)) == expected.sha256
}

func validFile(path string, expected asset) bool {
	info, err := os.Lstat(path)
	if err != nil || !info.Mode().IsRegular() || info.Size() != expected.size {
		return false
	}
	f, err := os.Open(path)
	if err != nil {
		return false
	}
	defer f.Close()
	opened, err := f.Stat()
	return err == nil && os.SameFile(info, opened) && copyVerified(io.Discard, f, expected)
}

func runtimePath(cache string) string {
	if !managedRuntime() {
		return bundledRuntime()
	}
	dir := filepath.Join(cache, runtimeDirectory)
	if info, err := os.Lstat(dir); err != nil || !info.IsDir() {
		return ""
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return ""
	}
	for _, entry := range entries {
		if _, pinned := runtimeFiles[entry.Name()]; pinned {
			continue
		}
		// Interrupted installs may leave CreateTemp's non-executable scratch files.
		suffix, scratch := strings.CutPrefix(entry.Name(), ".voice-")
		if !scratch || suffix == "" || strings.Trim(suffix, "0123456789") != "" {
			return ""
		}
	}
	for name, expected := range runtimeFiles {
		if !validFile(filepath.Join(dir, name), expected) {
			return ""
		}
	}
	return filepath.Join(dir, "whisper-cli.exe")
}

var downloads = &http.Client{
	Timeout: 15 * time.Minute,
	CheckRedirect: func(req *http.Request, via []*http.Request) error {
		if req.URL.Scheme != "https" || len(via) >= 8 {
			return http.ErrUseLastResponse
		}
		return nil
	},
}

func downloadAsset(ctx context.Context, url string, expected asset, dst io.Writer) error {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return ErrDownload
	}
	res, err := downloads.Do(req)
	if err != nil {
		return ErrDownload
	}
	defer res.Body.Close()
	if res.StatusCode != http.StatusOK || (res.ContentLength >= 0 && res.ContentLength != expected.size) ||
		!copyVerified(dst, res.Body, expected) {
		return ErrDownload
	}
	return nil
}

func installFile(ctx context.Context, path string, write func(io.Writer) error) error {
	f, err := os.CreateTemp(filepath.Dir(path), ".voice-*")
	if err != nil {
		return ErrDownload
	}
	defer os.Remove(f.Name())
	err = write(f)
	if err == nil {
		err = f.Sync()
	}
	closeErr := f.Close()
	if ctx.Err() != nil {
		return ErrCancelled
	}
	if err != nil || closeErr != nil || os.Rename(f.Name(), path) != nil {
		return ErrDownload
	}
	return nil
}

func installRuntime(ctx context.Context, cache string) error {
	var archive bytes.Buffer
	if err := downloadAsset(ctx, runtimeURL, runtimeAsset, &archive); err != nil {
		return err
	}
	return installArchive(ctx, filepath.Join(cache, runtimeDirectory), archive.Bytes(), runtimeFiles)
}

func installArchive(ctx context.Context, dir string, contents []byte, expectedFiles map[string]asset) error {
	archive, err := zip.NewReader(bytes.NewReader(contents), int64(len(contents)))
	if err != nil {
		return ErrDownload
	}
	if err := os.Mkdir(dir, 0700); err != nil && !os.IsExist(err) {
		return ErrDownload
	}
	if info, err := os.Lstat(dir); err != nil || !info.IsDir() {
		return ErrDownload
	}
	for name, expected := range expectedFiles {
		// Only paths named by the compiled manifest can land on disk.
		file, err := archive.Open("Release/" + name)
		if err != nil {
			return ErrDownload
		}
		if info, err := file.Stat(); err != nil || !info.Mode().IsRegular() || info.Size() != expected.size {
			file.Close()
			return ErrDownload
		}
		err = installFile(ctx, filepath.Join(dir, name), func(dst io.Writer) error {
			if !copyVerified(dst, file, expected) {
				return ErrDownload
			}
			return nil
		})
		file.Close()
		if err != nil {
			return err
		}
	}
	return nil
}
