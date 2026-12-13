package syncserver

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"videron/internal/syncclient"
	"videron/internal/workspacestore"
)

func TestBackupScheduleAndScope(t *testing.T) {
	for _, name := range []string{"AppData", "XDG_CONFIG_HOME", "HOME"} {
		t.Setenv(name, t.TempDir())
	}
	cat, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer cat.close()
	id := strings.Repeat("c", 64)
	if status, err := cat.create(projectInfo{id, "Second"}); err != nil || status != 201 {
		t.Fatal(status, err)
	}
	h := &service{projects: cat, token: newBearer()}
	host := httptest.NewTLSServer(h)
	defer host.Close()
	c := host.Client()
	local := t.TempDir()
	s, err := workspacestore.New[json.RawMessage]().Create(local, `{"name":"Book","notes":[{"id":"a","title":"start"}],"areas":[]}`, "")
	if err != nil {
		t.Fatal(err)
	}
	if _, err = s.EnsureLineage(); err != nil {
		t.Fatal(err)
	}
	profile := syncclient.Profile{Address: host.URL, Token: h.token}
	second := profile
	second.ProjectID = id
	for _, p := range []*syncclient.Profile{&profile, &second} {
		if _, err = p.Enroll(c, local, s.Lineage(), protectionRead(s), workspacestore.PublishNewFile); err != nil {
			t.Fatal(err)
		}
	}
	start := time.Now()
	run := func(delay time.Duration, n int) string {
		t.Helper()
		var log bytes.Buffer
		cat.runScheduled(start.Add(delay), &log, nil)
		list, err := profile.Backups(t.Context(), c, false, nil)
		if err != nil || log.Len() > 0 || list.Limit != 3 || len(list.Items) != n || list.Items[0].Kind != "auto" {
			t.Fatal(list, log.String(), err)
		}
		return list.Items[0].ID
	}
	first := run(0, 1)
	stale := profile
	stale.Lineage = strings.Repeat("d", 64)
	if _, err = stale.Backups(t.Context(), c, false, nil); !errors.Is(err, syncclient.ErrChanged) {
		t.Fatal("outdated lineage", err)
	}
	noAuth := profile
	noAuth.Token = ""
	if _, err = noAuth.Backups(t.Context(), c, false, nil); !errors.Is(err, syncclient.ErrAuth) {
		t.Fatal("anonymous", err)
	}
	if err = second.DownloadBackup(t.Context(), c, first, func(string, io.Reader) error { t.Fatal("cross-project read"); return nil }); !errors.Is(err, syncclient.ErrBackupMissing) {
		t.Fatal(err)
	}
	get := httptest.NewRequest(http.MethodGet, "/v1/backups?id=../identity.json", nil)
	get.Header.Set("Authorization", "Bearer "+h.token)
	get.Header.Set("X-Videron-Lineage", profile.Lineage)
	w := httptest.NewRecorder()
	h.ServeHTTP(w, get)
	if w.Code != 400 {
		t.Fatal(w.Code)
	}
	initial, err := profile.Manifest(c)
	if err != nil {
		t.Fatal(err)
	}
	if err = s.SaveBranch(`{"name":"Book","notes":[{"id":"a","title":"changed"}],"areas":[]}`); err != nil {
		t.Fatal(err)
	}
	if err = profile.Exchange(c, local, initial, protectionRead(s), workspacestore.PublishNewFile); err != nil {
		t.Fatal(err)
	}
	if run(23*time.Hour, 1) != first {
		t.Fatal("too soon")
	}
	next := run(24*time.Hour, 2)
	if next == first || run(48*time.Hour, 2) != next {
		t.Fatal("unchanged records should not rotate")
	}
	if status, err := cat.remove(id, "Second"); status != 204 || err != nil {
		t.Fatal(status, err)
	}
	if _, items, err := cat.rollingList(id); err != nil || len(items) != 0 {
		t.Fatal("deleted project left rolling copies", err)
	}
	if run(72*time.Hour, 2) != next {
		t.Fatal("neighbor affected by deletion")
	}
}
