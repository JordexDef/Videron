package projectbackup

import (
	"archive/tar"
	"bytes"
	"crypto/rand"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"

	"videron/internal/backupvault"
)

// Restore authenticates a project with its workspace password. Publish only
// a complete directory, and never write over a previous restore or live data.
func Restore(archivePath, targetDir, password string) error {
	source, err := directory(filepath.Dir(archivePath))
	if err != nil {
		return err
	}
	defer source.Close()
	f, err := regular(source, filepath.Base(archivePath))
	if err != nil {
		return err
	}
	defer f.Close()
	_, lineage, err := backupvault.Inspect(f)
	if err != nil {
		return err
	}
	if _, err = f.Seek(0, io.SeekStart); err != nil {
		return err
	}
	targetDir = filepath.Clean(targetDir)
	parent, err := directory(filepath.Dir(targetDir))
	if err != nil {
		return err
	}
	defer parent.Close()
	name := filepath.Base(targetDir)
	if _, err = parent.Lstat(name); !errors.Is(err, fs.ErrNotExist) {
		return fs.ErrExist
	}
	stage := ".restore-" + rand.Text()
	if err = parent.Mkdir(stage, 0700); err != nil {
		return err
	}
	defer parent.RemoveAll(stage)
	root, err := parent.OpenRoot(stage)
	if err != nil {
		return err
	}
	err = decrypt(root, f, password, lineage)
	if closeErr := root.Close(); err == nil {
		err = closeErr
	}
	if err != nil {
		return err
	}
	return publish(parent, stage, name)
}

func decrypt(root *os.Root, src io.Reader, password, lineage string) error {
	r, w := io.Pipe()
	done := make(chan error, 1)
	go func() {
		err := backupvault.Open(w, src, password, lineage)
		w.CloseWithError(err)
		done <- err
	}()
	err := extract(root, r, lineage)
	r.CloseWithError(err)
	if openErr := <-done; openErr != nil {
		return openErr
	}
	return err
}

func extract(root *os.Root, src io.Reader, lineage string) error {
	err := Visit(src, lineage, func(name string, size int64, data io.Reader) error {
		return create(root, name, func(w io.Writer) error {
			_, err := io.CopyN(w, data, size)
			return err
		})
	})
	if err != nil {
		return err
	}
	return syncDir(root)
}

// Visit validates a streamed server snapshot without unpacking it to disk.
// Treat the result as provisional until the archive AND its reader reach EOF.
func Visit(src io.Reader, lineage string, record func(string, int64, io.Reader) error) error {
	if !lineageID.MatchString(lineage) {
		return badBackup
	}
	const limit = maxTotal + maxFiles*1024 + 1024
	stream := &io.LimitedReader{R: src, N: limit}
	r := tar.NewReader(stream)
	seen := map[string]bool{}
	var expected int64 = 1024 // Require both tar end blocks, even at a record boundary.
	var total int64
	for count := 0; ; count++ {
		header, err := r.Next()
		if err == io.EOF {
			break
		}
		if err != nil {
			return err
		}
		if count >= maxFiles || header.Typeflag != tar.TypeReg || header.Format != tar.FormatUSTAR ||
			!allowed(header.Name, lineage) || seen[header.Name] || header.Size < 0 || header.Size > maxSize ||
			header.Name == Window && header.Size > MaxWindowBytes {
			return badBackup
		}
		total += header.Size
		if total > maxTotal {
			return badBackup
		}
		expected += 512 + (header.Size+511)/512*512
		seen[header.Name] = true
		var data io.Reader = r
		if header.Name == Window {
			raw, err := ReadWindow(r, header.Size, lineage)
			if err != nil {
				return err
			}
			data = bytes.NewReader(raw)
		}
		if err = record(header.Name, header.Size, data); err != nil {
			return err
		}
	}
	// Drive the decryptor through its authenticated end marker. A tar EOF
	// alone cannot prove that the entire archive was received.
	if n, err := io.Copy(io.Discard, io.LimitReader(src, 1)); err != nil || n != 0 ||
		!seen["main-"+lineage] || limit-stream.N != expected {
		return badBackup
	}
	return nil
}
