package voicetranscribe

import (
	"archive/zip"
	"context"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"
)

// Each pack is an immutable upstream release. Only files in its compiled
// manifest are extracted, including any optional model configuration Vosk reads.
type streamPack struct {
	directory string
	prefix    string
	url       string
	archive   asset
	files     map[string]asset
}

func streamPacks(language string) (streamPack, streamPack, string, error) {
	if !nativeStreamAvailable {
		return streamPack{}, streamPack{}, "", ErrUnavailable
	}
	var lib streamPack
	var libraryName string
	switch runtime.GOOS + "/" + runtime.GOARCH {
	case "windows/amd64":
		lib, libraryName = streamWindows, "libvosk.dll"
	case "linux/amd64":
		lib, libraryName = streamLinuxAMD, "libvosk.so"
	case "linux/arm64":
		lib, libraryName = streamLinuxARM, "libvosk.so"
	case "darwin/amd64", "darwin/arm64":
		lib, libraryName = streamMac, "libvosk.dyld"
	default:
		return streamPack{}, streamPack{}, "", ErrUnavailable
	}
	switch language {
	case "ru":
		return lib, streamRussian, libraryName, nil
	case "en":
		return lib, streamEnglish, libraryName, nil
	default:
		return streamPack{}, streamPack{}, "", ErrLanguage
	}
}

func (p streamPack) valid(dir string) bool {
	return p.check(dir, func(root string, item recognitionModel) bool {
		return validFile(filepath.Join(root, item.filename), item.asset)
	})
}

func (p streamPack) check(dir string, verify modelVerifier) bool {
	if info, err := os.Lstat(filepath.Dir(dir)); err != nil || !info.IsDir() {
		return false
	}
	seen := 0
	err := filepath.WalkDir(dir, func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if entry.IsDir() {
			return nil
		}
		name, err := filepath.Rel(dir, path)
		if err != nil {
			return err
		}
		expected, ok := p.files[filepath.ToSlash(name)]
		if !ok {
			return ErrModel
		}
		item := recognitionModel{filename: filepath.Join(p.directory, name), asset: expected}
		if !verify(filepath.Dir(dir), item) {
			return ErrModel
		}
		seen++
		return nil
	})
	return err == nil && seen == len(p.files)
}

func streamingPaths(cache, language string) (library, model string, err error) {
	lib, m, libraryName, err := streamPacks(language)
	if err != nil {
		return "", "", err
	}
	root := filepath.Join(cache, "vosk")
	libDir, modelDir := filepath.Join(root, lib.directory), filepath.Join(root, m.directory)
	check := streamVerification(false)
	if !lib.check(libDir, check) || !m.check(modelDir, check) {
		return "", "", ErrModel
	}
	return filepath.Join(libDir, libraryName), modelDir, nil
}

func StreamingStatus(language string) Status {
	lib, model, _, err := streamPacks(language)
	cache, cacheErr := cacheDir()
	if err != nil || cacheErr != nil {
		return Status{}
	}
	status := Status{Supported: true}
	check := streamVerification(true)
	for _, pack := range []streamPack{lib, model} {
		if !pack.check(filepath.Join(cache, "vosk", pack.directory), check) {
			status.DownloadBytes += pack.archive.size
		}
	}
	status.Ready = status.DownloadBytes == 0
	return status
}

func (e *Engine) PrepareStreaming(parent context.Context, language string, allowed func() bool) (Status, error) {
	lib, model, _, err := streamPacks(language)
	if err != nil {
		return Status{}, err
	}
	cache, err := cacheDir()
	if err != nil {
		return Status{}, err
	}
	ctx, finish, err := e.begin(parent, 20*time.Minute, false)
	if err != nil {
		return Status{}, err
	}
	defer finish()
	for _, pack := range []streamPack{lib, model} {
		if cancelled(ctx, allowed) {
			return Status{}, ErrCancelled
		}
		err := pack.install(ctx, filepath.Join(cache, "vosk"))
		if cancelled(ctx, allowed) {
			return Status{}, ErrCancelled
		}
		if err != nil {
			return Status{}, err
		}
	}
	return Status{Supported: true, Ready: true}, nil
}

func (p streamPack) install(ctx context.Context, root string) error {
	dest := filepath.Join(root, p.directory)
	if p.check(dest, streamVerification(false)) {
		return nil
	}
	if err := os.MkdirAll(root, 0700); err != nil {
		return ErrDownload
	}
	if info, err := os.Lstat(root); err != nil || !info.IsDir() {
		return ErrDownload
	}
	work, err := os.MkdirTemp(root, ".install-*")
	if err != nil {
		return ErrDownload
	}
	defer os.RemoveAll(work)
	f, err := os.Create(filepath.Join(work, "archive"))
	if err != nil {
		return ErrDownload
	}
	defer f.Close()
	if err = downloadAsset(ctx, p.url, p.archive, f); err != nil {
		return err
	}
	reader, err := zip.NewReader(f, p.archive.size)
	if err != nil {
		return ErrDownload
	}
	staging := filepath.Join(work, "ready")
	if err = p.extract(ctx, reader, staging); err != nil {
		return err
	}
	if ctx.Err() != nil {
		return ErrCancelled
	}
	if os.Rename(staging, dest) == nil || p.valid(dest) {
		return nil
	}
	// A damaged older copy can exist. Move it aside as a whole; no caller
	// can observe a mixture of old and new model or native library files.
	backup := filepath.Join(work, "previous")
	releaseStreamVerification()
	if os.Rename(dest, backup) != nil {
		return ErrDownload
	}
	if err = os.Rename(staging, dest); err != nil && !p.valid(dest) {
		_ = os.Rename(backup, dest)
		return ErrDownload
	}
	return nil
}

func (p streamPack) extract(ctx context.Context, reader *zip.Reader, dest string) error {
	if len(reader.File) > 256 {
		return ErrDownload
	}
	seen := make(map[string]bool, len(p.files))
	for _, entry := range reader.File {
		if ctx.Err() != nil {
			return ErrCancelled
		}
		name, matched := strings.CutPrefix(entry.Name, p.prefix)
		expected, ok := p.files[name]
		if !matched || !ok {
			continue
		}
		if seen[name] || !entry.Mode().IsRegular() || entry.UncompressedSize64 != uint64(expected.size) {
			return ErrDownload
		}
		path := filepath.Join(dest, filepath.FromSlash(name))
		if os.MkdirAll(filepath.Dir(path), 0700) != nil {
			return ErrDownload
		}
		src, err := entry.Open()
		if err != nil {
			return ErrDownload
		}
		out, err := os.OpenFile(path, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
		if err != nil {
			src.Close()
			return ErrDownload
		}
		valid := copyVerified(out, src, expected)
		closeErr := out.Close()
		src.Close()
		if !valid || closeErr != nil {
			return ErrDownload
		}
		seen[name] = true
	}
	if len(seen) != len(p.files) {
		return ErrDownload
	}
	return nil
}
