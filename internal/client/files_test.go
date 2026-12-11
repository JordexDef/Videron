package client

import (
	"bytes"
	"context"
	"encoding/base64"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"videron/internal/noteexport"
)

func TestSaveNoteAttachment(t *testing.T) {
	a, _ := testStore(t)
	dir := t.TempDir()
	output := filepath.Join(dir, "chosen.bin")
	var options SaveFileOptions
	target := output
	a.hooks.SaveFile = func(_ context.Context, opt SaveFileOptions) (string, error) { options = opt; return target, nil }
	content := []byte{0, 255, 1, 128, 10}
	ok, err := a.SaveNoteAttachment(`../../other\CON.bad`, base64.StdEncoding.EncodeToString(content), "Save my file")
	if err != nil || !ok || options.DefaultFilename != "_CON.bad" || options.Title != "Save my file" {
		t.Fatalf("save: %v %v %+v", ok, err, options)
	}
	data, err := os.ReadFile(output)
	if err != nil || !bytes.Equal(data, content) {
		t.Fatal(data, err)
	}
	ok, err = a.SaveNoteAttachment("данные:1.bin", "", "en")
	if !ok || err != nil || options.DefaultFilename != "данные-1.bin" {
		t.Fatal(ok, err, options)
	}
	if info, err := os.Stat(output); err != nil || info.Size() != 0 {
		t.Fatal("empty file was not saved")
	}
	if ok, err = a.SaveNoteAttachment(".gitignore", "", "en"); !ok || err != nil || options.DefaultFilename != ".gitignore" {
		t.Fatal("portable dotfile", options, err)
	}
	if ok, err = a.SaveNoteAttachment(strings.Repeat("ж", 150)+".pdf", "", "en"); !ok || err != nil || !strings.HasSuffix(options.DefaultFilename, ".pdf") {
		t.Fatal("long filename lost its extension", options, err)
	}
	target = ""
	ok, err = a.SaveNoteAttachment("chosen.bin", "YQ==", "Save")
	if ok || err != nil {
		t.Fatal("cancellation", ok, err)
	}
	if info, err := os.Stat(output); err != nil || info.Size() != 0 {
		t.Fatal("cancel changed destination")
	}
	target = output
	a.hooks.SaveFile = func(context.Context, SaveFileOptions) (string, error) {
		t.Fatal("picker received invalid data")
		return "", nil
	}
	for _, bad := range []string{"YQ", "YQ==\n", "YR==", "YQ==!", "data:app/pdf;base64,YQ=="} {
		if ok, err = a.SaveNoteAttachment("test", bad, "ru"); ok || !errors.Is(err, noteexport.ErrFormat) {
			t.Errorf("accepted %q", bad)
		}
	}
	if ok, err = a.SaveNoteAttachment("test", strings.Repeat("A", base64.StdEncoding.EncodedLen(16<<20)), "en"); ok || !errors.Is(err, noteexport.ErrLimit) {
		t.Fatal("oversized decoded data", err)
	}
}

func TestSessionLockRevokesAttachmentPicker(t *testing.T) {
	a, _ := testStore(t)
	output := filepath.Join(t.TempDir(), "file.bin")
	a.hooks.SaveFile = func(context.Context, SaveFileOptions) (string, error) { a.LockSession(""); return output, nil }
	ok, err := a.SaveNoteAttachment("file.bin", "MTIz", "en")
	if ok || !errors.Is(err, errLocked) {
		t.Fatal(ok, err)
	}
	if _, err := os.Stat(output); !os.IsNotExist(err) {
		t.Fatal("attachment was written after lock", err)
	}
}
