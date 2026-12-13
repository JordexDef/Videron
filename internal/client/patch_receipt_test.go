package client

import (
	"crypto/sha256"
	"errors"
	"fmt"
	"testing"
)

func TestPrivacyChangeReceiptBoundToExactPatchAndBaseline(t *testing.T) {
	a, _ := testStore(t)
	folder := t.TempDir()
	if err := a.CreateFolderSpace(folder, spaceFixture, testPass); err != nil {
		t.Fatal(err)
	}
	if err := a.ProtectProject(libraryPrefix+originalNote+librarySuffix, testPass); err != nil {
		t.Fatal(err)
	}
	for _, path := range []string{"", folder} {
		const edit = `{"notes":{"edit":[{"id":"note-a","set":{"title":"тест"}}]}}`
		patch := edit
		head := a.CatalogRevision
		save := a.SaveCatalogPatch
		if path == "" {
			patch = `{"spaces":{"personal":` + edit + `}}`
		} else {
			head = func() (string, error) { return a.FolderPatchRevision(path) }
			save = func(from, patch string) (string, error) { return a.SaveFolderPatch(path, from, patch) }
		}
		initial, err := head()
		if err != nil {
			t.Fatal(err)
		}
		digest := fmt.Sprintf("%x", sha256.Sum256([]byte(patch)))
		check := func(from, hash, want string) {
			t.Helper()
			got, err := a.AcceptedPatchRevision(path, from, hash)
			if err != nil || got != want {
				t.Fatal("incorrect patch receipt", err)
			}
		}
		check(initial, digest, "")
		next, err := save(initial, patch)
		if err != nil || next == initial {
			t.Fatal("could not write fixture patch", err)
		}
		check(initial, digest, next)
		check(initial, digest[1:], "")
		check(next, digest, "")
		if got, err := head(); err != nil || got != next {
			t.Fatal("checking the receipt changed the version", err)
		}
	}
	a.LockSession("")
	if _, err := a.AcceptedPatchRevision("", "", ""); !errors.Is(err, errLocked) {
		t.Fatal("receipt available while locked", err)
	}
}
