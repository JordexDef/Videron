package syncworkspace

import (
	"bytes"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"videron/internal/syncclient"
	"videron/internal/syncclient/synctest"
	"videron/internal/vault"
	"videron/internal/workspacestore"
)

// Inspect the whole directory, including old generations and temporary
// files. Checking the current manifest alone would miss plaintext leftovers.
func checkProtectedFiles(t *testing.T, dir string, s *workspacestore.Session, minRevisions int, samples ...string) {
	t.Helper()
	var mains, revisions, objects int
	seen := map[string]bool{}
	err := filepath.WalkDir(dir, func(path string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() {
			return err
		}
		raw, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		for _, sample := range samples {
			if bytes.Contains(raw, []byte(sample)) {
				t.Fatal("plaintext remained on disk", path)
			}
		}
		name := entry.Name()
		var id, kind string
		scope := workspacestore.SyncScope
		switch {
		case name == workspacestore.Filename || strings.HasPrefix(name, "main-"):
			scope = workspacestore.Format
			mains++
		case strings.HasPrefix(name, "objects-"), strings.HasPrefix(name, "revisions-"):
			kind, id, _ = strings.Cut(name, "-")
		case filepath.Base(filepath.Dir(path)) == "objects", filepath.Base(filepath.Dir(path)) == "revisions":
			kind, id = filepath.Base(filepath.Dir(path)), name
		default:
			return nil
		}
		if kind != "" {
			id = s.Lineage() + "/" + kind + "/" + strings.TrimSuffix(id, ".json")
			if kind == "objects" {
				objects++
			} else {
				revisions++
			}
		}
		env, err := vault.ParseEnvelope(raw, scope)
		if err != nil {
			t.Fatal("unprotected document", path, err)
		}
		data, err := s.Key().Open(env, id)
		if err != nil {
			t.Fatal("record does not authenticate under the new key", path, err)
		}
		defer clear(data)
		for _, sample := range samples {
			if bytes.Contains(data, []byte(sample)) {
				seen[sample] = true
			}
		}
		return nil
	})
	if err != nil || mains != 1 || revisions < minRevisions || objects == 0 || len(seen) != len(samples) {
		t.Fatal("missing protected data", dir, err, mains, revisions, objects, seen)
	}
}

func TestProtectLocalWorkspaceWithoutServer(t *testing.T) {
	useTestProfileDirectory(t)
	store := workspacestore.New[enrollmentNote]()
	f := newEnrollmentFixture(t, store, enrollmentDoc("local private note", "local second note"), "")
	const password = "local workspace password"
	expected := f.session.PatchRevision()
	if _, err := Protect(f.dir, password, expected, true, false, f.access); !errors.Is(err, syncclient.ErrChanged) {
		t.Fatal("silently protected only the local copy after losing the connection profile", err)
	}
	if _, err := Protect(f.dir, "weak", expected, false, false, f.access); !errors.Is(err, vault.ErrWeak) {
		t.Fatal(err)
	}
	if f.session.Key() != nil {
		t.Fatal("weak password left an encrypted document")
	}
	if err := f.session.SaveBranch(enrollmentDoc("edited before protect", "local second note")); err != nil {
		t.Fatal(err)
	}
	if _, err := Protect(f.dir, password, expected, false, false, f.access); !errors.Is(err, syncclient.ErrChanged) {
		t.Fatal("stale editor revision accepted", err)
	}
	result, err := Protect(f.dir, password, f.session.PatchRevision(), false, false, f.access)
	if err != nil || result.Head != f.session.Head() || result.CleanupPending || f.session.Key() == nil {
		t.Fatal(result, err)
	}
	checkProtectedFiles(t, f.dir, f.session, 2, "local private note", "edited before protect")
	reopened, data, err := store.Open(f.dir, password, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer reopened.Key().Forget()
	if data != f.session.Payload() || reopened.Head() != result.Head {
		t.Fatal("wrong workspace after reopening")
	}
}

func TestRecoverAcceptedProtectionAfterConcurrentLocalEdit(t *testing.T) {
	useTestProfileDirectory(t)
	const password = "another space password"
	server := synctest.NewServer(t, "test server password")
	store := workspacestore.New[enrollmentNote]()
	a := newEnrollmentFixture(t, store, enrollmentDoc("early version", "other text"), "")
	p, err := syncclient.ParsePairCode(server.Code)
	if err != nil {
		t.Fatal(err)
	}
	if err = Connect(a.dir, p, a.access); err != nil {
		t.Fatal(err)
	}
	edit := enrollmentDoc("late local edit", "other text")
	_, err = ProtectWithProgress(a.dir, password, a.session.PatchRevision(), true, false, a.access, func(step string) {
		if step == "commit" {
			if err := a.session.SaveBranch(edit); err != nil {
				t.Fatal(err)
			}
		}
	}, syncclient.BackupPolicy{Mode: "none"})
	if !errors.Is(err, ErrProtectionPending) || a.session.Key() != nil || a.session.Payload() != edit {
		t.Fatal("unsafe local commit", err)
	}
	if _, err = Sync(a.dir, a.access); !errors.Is(err, ErrProtectionChanged) {
		t.Fatal("sync should request the new password", err)
	}
	if _, err = Protect(a.dir, password, a.session.PatchRevision(), true, true, a.access); err != nil {
		t.Fatal("recovery", err)
	}
	if a.session.Key() == nil || a.session.Payload() != edit {
		t.Fatal("lost local edit during recovery")
	}
	if _, err = Sync(a.dir, a.access); err != nil {
		t.Fatal("sync after recovery", err)
	}
	server.Stop()
	for _, dir := range []string{a.dir, server.Dir} {
		checkProtectedFiles(t, dir, a.session, 2, "early version", "late local edit")
	}
}

func TestProtectExistingServerWorkspaceWithOfflineEdits(t *testing.T) {
	useTestProfileDirectory(t)
	const login, password = "server connection password", "different workspace password"
	const original, stable = "original first note", "original second note"
	const online, offline, after = "history on server only", "second client offline", "second client after switch"
	const first, final = "new first note", "first note after merge"
	server := synctest.NewServer(t, login)
	store := workspacestore.New[enrollmentNote]()
	a := newEnrollmentFixture(t, store, enrollmentDoc(original, stable), "")
	profile, err := syncclient.VerifyCredentials(t.Context(), server.Addr, login)
	if err != nil {
		t.Fatal(err)
	}
	if err = Connect(a.dir, profile, a.access); err != nil {
		t.Fatal(err)
	}
	b := &enrollmentFixture{dir: t.TempDir()}
	if err = os.CopyFS(b.dir, os.DirFS(a.dir)); err != nil {
		t.Fatal(err)
	}
	b.session, _, err = store.Open(b.dir, "", nil)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { b.session.Key().Forget() }()
	pair, err := syncclient.ParsePairCode(server.Code)
	if err != nil {
		t.Fatal(err)
	}
	if err = Connect(b.dir, pair, b.access); err != nil {
		t.Fatal(err)
	}
	old := a.session.Lineage()
	save := func(f *enrollmentFixture, x, y string) {
		t.Helper()
		if err := f.session.SaveBranch(enrollmentDoc(x, y)); err != nil {
			t.Fatal(err)
		}
	}
	sync := func(f *enrollmentFixture) {
		t.Helper()
		if _, err := Sync(f.dir, f.access); err != nil {
			t.Fatal(err)
		}
	}
	protect := func(f *enrollmentFixture, secret string, adopt bool) (ProtectionResult, error) {
		return Protect(f.dir, secret, f.session.PatchRevision(), true, adopt, f.access)
	}
	// A must pull B's historical branch even though A has not polled it.
	// Each device also holds independent, unacknowledged edits.
	save(b, original, online)
	sync(b)
	save(b, original, offline)
	save(a, first, stable)
	result, err := protect(a, password, false)
	if err != nil || result.Head != a.session.Head() || result.CleanupPending || result.ProfilePending ||
		a.session.Key() == nil || old == a.session.Lineage() {
		t.Fatal("protect", result, err)
	}
	checkProtectedFiles(t, a.dir, a.session, 3, original, online, first)
	server.Stop()
	checkProtectedFiles(t, server.Dir, a.session, 3, original, online, first)
	server.Start(t)
	if _, err = Sync(b.dir, b.access); !errors.Is(err, ErrProtectionChanged) {
		t.Fatal("old client should be told to unlock the new protection", err)
	}
	if _, err = protect(b, password, false); !errors.Is(err, ErrProtectionChanged) {
		t.Fatal("old client must not start a second migration", err)
	}
	save(b, original, after)
	if _, err = protect(b, login, true); !errors.Is(err, vault.ErrPassword) {
		t.Fatal("server password accepted as workspace password", err)
	}
	if b.session.Key() != nil || b.session.Lineage() != old || b.session.Payload() != enrollmentDoc(original, after) {
		t.Fatal("failed unlock changed the old working copy")
	}
	result, err = protect(b, password, true)
	if err != nil || result.Head != b.session.Head() || result.CleanupPending || result.ProfilePending ||
		b.session.Key() == nil || b.session.Lineage() != a.session.Lineage() {
		t.Fatal("adopt", result, err)
	}
	checkProtectedFiles(t, b.dir, b.session, 5, original, online, first, offline, after)
	if info, err := ConnectionInfo(b.dir, b.access); err != nil || info.UploadState == "confirmed" {
		t.Fatal("local branch incorrectly acknowledged", err)
	}
	merge := func(f *enrollmentFixture, want, merged string) {
		t.Helper()
		u, err := f.session.Poll(true, "")
		if err != nil || u.Token == "" || u.Remote != want {
			t.Fatal("incoming branch", u, err)
		}
		if err := f.session.CommitMerge(u.Token, merged); err != nil {
			t.Fatal(err)
		}
	}
	merge(b, enrollmentDoc(first, stable), enrollmentDoc(first, after))
	sync(b)
	sync(a)
	merge(a, enrollmentDoc(first, after), enrollmentDoc(first, after))
	save(a, final, after)
	sync(a)
	sync(b)
	merge(b, enrollmentDoc(final, after), enrollmentDoc(final, after))
	if a.session.Head() != b.session.Head() {
		t.Fatal("clients did not converge")
	}
	server.Stop()
	for _, dir := range []string{a.dir, b.dir, server.Dir} {
		checkProtectedFiles(t, dir, a.session, 7, original, online, first, offline, after, final)
	}
}
