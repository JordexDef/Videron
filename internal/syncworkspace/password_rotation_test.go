package syncworkspace

import (
	"errors"
	"io"
	"os"
	"strings"
	"testing"

	"videron/internal/syncclient"
	"videron/internal/syncclient/synctest"
	"videron/internal/syncserver"
	"videron/internal/vault"
	"videron/internal/workspacestore"
)

// Rotating the server login revokes both forms of client credential. It must
// neither acknowledge pending local edits nor change the encrypted space key.
func TestServerPasswordRotationWithEncryptedOfflineEdit(t *testing.T) {
	useTestProfileDirectory(t)
	const oldLogin, nextLogin = "Previous server passphrase", "Replacement server passphrase"
	const spacePassword = "Independent space passphrase"
	const edit = "Pending edit made while disconnected"
	server := synctest.NewServer(t, oldLogin)
	store := workspacestore.New[enrollmentNote]()
	a := newEnrollmentFixture(t, store, enrollmentDoc("Before", "Other"), spacePassword)
	login := func(password string) syncclient.Profile {
		t.Helper()
		p, err := syncclient.VerifyCredentials(t.Context(), server.Addr, password)
		if err != nil {
			t.Fatal(err)
		}
		return p
	}
	original := login(oldLogin)
	if err := Connect(a.dir, original, a.access); err != nil {
		t.Fatal(err)
	}

	// A second working copy was connected with an older pairing link.
	b := &enrollmentFixture{dir: t.TempDir()}
	if err := os.CopyFS(b.dir, os.DirFS(a.dir)); err != nil {
		t.Fatal(err)
	}
	var err error
	b.session, _, err = store.Open(b.dir, spacePassword, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer b.session.Key().Forget()
	pair, err := syncclient.ParsePairCode(server.Code)
	if err != nil {
		t.Fatal(err)
	}
	if err = Connect(b.dir, pair, b.access); err != nil {
		t.Fatal(err)
	}

	server.Stop()
	if err = a.session.SaveBranch(enrollmentDoc(edit, "Other")); err != nil {
		t.Fatal(err)
	}
	before, err := ConnectionInfo(a.dir, a.access)
	if err != nil || before.UploadState != "pending" {
		t.Fatal("offline edit not pending", err)
	}
	if err = syncserver.RunWithInput([]string{"-set-password", "-data", server.Dir}, strings.NewReader(nextLogin+"\n"), io.Discard, io.Discard); err != nil {
		t.Fatal(err)
	}
	server.Start(t)
	for _, f := range []*enrollmentFixture{a, b} {
		if _, err := Sync(f.dir, f.access); !errors.Is(err, syncclient.ErrAuth) {
			t.Fatal("expected expired connection after rotation", err)
		}
	}
	if info, err := ConnectionInfo(a.dir, a.access); err != nil || info != before {
		t.Fatal("rejected sync changed the acknowledged revision or connection state", err)
	}
	if _, err := syncclient.VerifyCredentials(t.Context(), server.Addr, oldLogin); !errors.Is(err, syncclient.ErrAuth) {
		t.Fatal("old server password was not rejected", err)
	}
	fresh := login(nextLogin)
	if fresh.Pin != original.Pin || fresh.Lineage != a.session.Lineage() {
		t.Fatal("rotation changed the pinned identity or project")
	}
	if _, _, err := store.Open(a.dir, nextLogin, nil); !errors.Is(err, vault.ErrPassword) {
		t.Fatal("server password should not unlock the shared folder", err)
	}
	if err := Connect(a.dir, fresh, a.access); err != nil {
		t.Fatal(err)
	}
	if info, err := ConnectionInfo(a.dir, a.access); err != nil || info.UploadState != "confirmed" {
		t.Fatal("reconnect did not confirm the pending edit", err)
	}
	if err := Connect(b.dir, login(nextLogin), b.access); err != nil {
		t.Fatal(err)
	}
	update, err := b.session.Poll(true, "")
	if err != nil || update.Token == "" || !strings.Contains(update.Remote, edit) {
		t.Fatal("second client did not receive the offline edit", err)
	}
}
