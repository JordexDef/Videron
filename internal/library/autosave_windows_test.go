package library

import (
	"bytes"
	"errors"
	"os"
	"strings"
	"testing"
	"time"

	"golang.org/x/sys/windows"
	"videron/internal/syncclient"
)

func TestAutosaveDuringWindowsReader(t *testing.T) {
	for _, tc := range []struct {
		name                    string
		encrypted, externalEdit bool
	}{
		{"plain", false, false}, {"encrypted", true, false}, {"competing_edit", false, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			app, path := testLibrary(t)
			initial := libraryPrefix + originalNote + librarySuffix
			var err error
			if tc.encrypted {
				err = app.ProtectProject(testStorage, initial, testPass)
			} else {
				err = app.Save(testStorage, initial)
			}
			if err != nil {
				t.Fatal(err)
			}
			rev, err := app.CatalogRevision()
			if err != nil {
				t.Fatal(err)
			}
			name, err := windows.UTF16PtrFromString(path)
			if err != nil {
				t.Fatal(err)
			}
			// Indexers can open for read and share writes without sharing deletion.
			h, err := windows.CreateFile(name, windows.GENERIC_READ, windows.FILE_SHARE_READ|windows.FILE_SHARE_WRITE,
				nil, windows.OPEN_EXISTING, 0, 0)
			if err != nil {
				t.Fatal(err)
			}
			external := strings.Replace(initial, "note-a", "note-b", 1)
			closed := make(chan error, 1)
			time.AfterFunc(80*time.Millisecond, func() {
				var err error
				if tc.externalEdit {
					err = os.WriteFile(path, []byte(external), 0600)
				}
				closed <- errors.Join(err, windows.CloseHandle(h))
			})
			newRev, saveErr := app.SaveCatalogPatch(testStorage, rev, `{"spaces":{"personal":{"notes":{"put":[{"id":"note-a","plain":"checked-reader-save"}]}}}}`)
			if err := <-closed; err != nil {
				t.Fatal(err)
			}
			raw := stored(t, path)
			if tc.externalEdit {
				if !errors.Is(saveErr, syncclient.ErrChanged) || saveErr.Error() != "VD_CHANGED" || string(raw) != external {
					t.Fatalf("overlapping edit: %v", saveErr)
				}
				return
			}
			if saveErr != nil || newRev == rev {
				t.Fatalf("autosave failed: %v (sharing=%t, denied=%t)", saveErr,
					errors.Is(saveErr, windows.ERROR_SHARING_VIOLATION), errors.Is(saveErr, windows.ERROR_ACCESS_DENIED))
			}
			if tc.encrypted && bytes.Contains(raw, []byte("checked-reader-save")) {
				t.Fatal("encrypted autosave wrote plaintext")
			}
			app.Close()
			if tc.encrypted {
				var payload string
				payload, err = app.UnlockProject(testStorage, testPass, nil)
				raw = []byte(payload)
			}
			if err != nil || !bytes.Contains(raw, []byte("checked-reader-save")) {
				t.Fatal("saved edit missing", err)
			}
		})
	}
}
