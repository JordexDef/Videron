package workspacestore

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	"golang.org/x/sys/windows"
)

// Schedule the external in-place writer immediately after the final check,
// instead of hoping two independent timers hit the narrow commit window.
func TestCatalogReplacementExcludesInPlaceWriter(t *testing.T) {
	dir := t.TempDir()
	path, temp := filepath.Join(dir, "catalog"), filepath.Join(dir, "local.tmp")
	if err := os.WriteFile(path, []byte("original"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(temp, []byte("local"), 0600); err != nil {
		t.Fatal(err)
	}
	var writerErr error
	err := replaceCheckedFile(temp, path, func(path string) error {
		current, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		if string(current) != "original" {
			return errChanged
		}
		writerErr = os.WriteFile(path, []byte("external"), 0600)
		return nil
	})
	final, readErr := os.ReadFile(path)
	if readErr != nil {
		t.Fatal(readErr)
	}
	if writerErr == nil {
		if !errors.Is(err, errChanged) || string(final) != "external" {
			t.Fatalf("successful external write lost: result %q, save %v", final, err)
		}
	} else if !errors.Is(writerErr, windows.ERROR_SHARING_VIOLATION) || err != nil || string(final) != "local" {
		t.Fatalf("external write %v, save %v, result %q", writerErr, err, final)
	}
}
