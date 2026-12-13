package syncworkspace

import (
	"errors"
	"strings"
	"testing"

	"videron/internal/syncclient"
	"videron/internal/syncclient/synctest"
)

func TestDeviceReuseBeforeChoosingProject(t *testing.T) {
	useTestProfileDirectory(t)
	const password = "temporary server passphrase"
	s := synctest.NewServer(t, password)
	var tickets Tickets
	defer tickets.Reset()
	verify := func() syncclient.Profile {
		t.Helper()
		result, err := tickets.Verify(t.Context(), tickets.Generation(), s.Addr, password)
		if err != nil {
			t.Fatal(err)
		}
		p, err := tickets.Resolve(result.Ticket)
		if err != nil {
			t.Fatal(err)
		}
		return p
	}
	first := verify()
	if second := verify(); first.Token != second.Token || first.DeviceID != second.DeviceID || first.DeviceID == "" {
		t.Fatal("duplicate device before choosing a project")
	}
	if _, err := tickets.Verify(t.Context(), tickets.Generation(), s.Addr, "wrong password"); !errors.Is(err, syncclient.ErrAuth) {
		t.Fatal("live ticket skipped password verification", err)
	}
	tickets.Reset()
	if separate := verify(); separate.Token == first.Token || separate.DeviceID == first.DeviceID {
		t.Fatal("unsaved grant retained after ticket reset")
	}
}

func TestDeviceCopiesShareOnlyThePinnedGrant(t *testing.T) {
	useTestProfileDirectory(t)
	const password = "temporary device login"
	s := synctest.NewServer(t, password)
	legacy, err := syncclient.ParsePairCode(s.Code)
	if err != nil {
		t.Fatal(err)
	}
	legacy.Lineage = strings.Repeat("a", 64)
	sibling := legacy
	sibling.ManualConnect = true
	sibling.ProjectName = "Named project"
	sibling.ProjectID = strings.Repeat("c", 64)
	sibling.Lineage = strings.Repeat("d", 64)
	sibling.SyncedHead = "known-revision"
	sibling.LastSync = 123456789
	sibling.Token = strings.Repeat("b", 64) // A second kind of old shared token.
	unrelated := sibling
	unrelated.Pin = strings.Repeat("e", 64)
	unrelated.Token = legacy.Token
	separate := sibling
	separate.LastSync = 1 // Older independent connection for the same server.
	separate.DeviceID = strings.Repeat("f", 64)
	paths := []string{t.TempDir(), t.TempDir(), t.TempDir(), t.TempDir()}
	initial := []syncclient.Profile{legacy, sibling, unrelated, separate}
	for i, path := range paths {
		if err := StoreProfile(path, initial[i]); err != nil {
			t.Fatal(err)
		}
	}
	ctx := t.Context()
	if err := UpdateDeviceCopies(legacy, unrelated); !errors.Is(err, syncclient.ErrCode) {
		t.Fatal("accepted a different server identity", err)
	}
	fresh, err := legacy.VerifyDevice(WithLocalDevice(ctx), password)
	if err != nil {
		t.Fatal(err)
	}
	if err := StoreProfile(paths[0], fresh); err != nil {
		t.Fatal(err)
	}
	if err := UpdateDeviceCopies(legacy, fresh); err != nil {
		t.Fatal(err)
	}
	sibling.Token, sibling.DeviceID = fresh.Token, fresh.DeviceID
	expected := []syncclient.Profile{fresh, sibling, unrelated, separate}
	for i, path := range paths {
		loaded, err := LoadProfile(path)
		if err != nil || loaded == nil || *loaded != expected[i] {
			t.Fatal("migration changed project metadata or the wrong profile", i, err)
		}
	}
	var tickets Tickets
	verified, err := tickets.Verify(ctx, tickets.Generation(), s.Addr, password)
	if err != nil {
		t.Fatal(err)
	}
	defer tickets.Reset()
	reused, err := tickets.Resolve(verified.Ticket)
	if err != nil || reused.Token != fresh.Token || reused.DeviceID != fresh.DeviceID {
		t.Fatal("new project login created a duplicate grant", err)
	}
}
