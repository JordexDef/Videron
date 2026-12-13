package syncclient

import (
	"bytes"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"videron/internal/backupvault"
	"videron/internal/syncclient/protectwire"
	"videron/internal/vault"
)

func TestProtectDoesNotUploadToOlderServer(t *testing.T) {
	server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodGet || r.URL.Path != "/v1/protect" {
			t.Error("attempted an upload before checking server support")
		}
		http.NotFound(w, r)
	}))
	defer server.Close()
	p := Profile{Address: server.URL, Lineage: strings.Repeat("a", 64)}
	m := Manifest{Lineage: p.Lineage, Main: strings.Repeat("b", 64), Files: map[string]string{}}
	err := p.Protect(server.Client(), m, t.TempDir(), strings.Repeat("c", 64), func(_, _, _, _ string) ([]byte, error) {
		t.Error("older server caused local read")
		return nil, ErrFolder
	})
	if !errors.Is(err, ErrProtectionUnsupported) {
		t.Fatal(err)
	}
}

func TestProtectRejectsBackupDowngradeBeforeUpload(t *testing.T) {
	for _, tc := range []struct {
		name, version, mode, count string
		confirm                    BackupPolicy
		want                       error
	}{
		{"old version", "1", "none", "0", BackupPolicy{}, ErrProtectionUnsupported},
		{"missing policy", protectwire.Version, "", "0", BackupPolicy{}, ErrProtectionUnsupported},
		{"unknown policy", protectwire.Version, "other", "0", BackupPolicy{}, ErrProtectionUnsupported},
		{"missing count", protectwire.Version, "managed", "", BackupPolicy{}, ErrProtectionUnsupported},
		{"negative count", protectwire.Version, "managed", "-1", BackupPolicy{}, ErrProtectionUnsupported},
		{"noncanonical count", protectwire.Version, "managed", "01", BackupPolicy{}, ErrProtectionUnsupported},
		{"unmanaged nonzero", protectwire.Version, "none", "1", BackupPolicy{}, ErrProtectionUnsupported},
		{"policy changed after confirmation", protectwire.Version, "none", "0", BackupPolicy{"managed", 0}, ErrBackupPolicyChanged},
		{"count changed after confirmation", protectwire.Version, "managed", "1", BackupPolicy{"managed", 2}, ErrBackupPolicyChanged},
		{"key unavailable", protectwire.Version, "managed", "1", BackupPolicy{"managed", 1}, ErrServerBackups},
	} {
		t.Run(tc.name, func(t *testing.T) {
			server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.Method != http.MethodGet || r.URL.Path != "/v1/protect" {
					t.Error("attempted an upload after invalid policy")
				}
				w.Header().Set("X-Videron-Protection", tc.version)
				if tc.mode != "" {
					w.Header().Set("X-Videron-Backups", tc.mode)
				}
				if tc.count != "" {
					w.Header().Set("X-Videron-Backup-Count", tc.count)
				}
				w.WriteHeader(http.StatusNoContent)
			}))
			defer server.Close()
			p := Profile{Address: server.URL, Lineage: strings.Repeat("a", 64)}
			m := Manifest{Lineage: p.Lineage, Main: strings.Repeat("b", 64), Files: map[string]string{}}
			mode, err := p.ProtectWithBackups(server.Client(), m, t.TempDir(), strings.Repeat("c", 64),
				func(_, _, _, _ string) ([]byte, error) {
					t.Error("invalid policy caused local read")
					return nil, ErrFolder
				}, nil, nil, tc.confirm)
			if mode != "" || !errors.Is(err, tc.want) {
				t.Fatalf("got %q %v, want %v", mode, err, tc.want)
			}
		})
	}
}

func TestProtectChecksBackupPolicyAndAcknowledgement(t *testing.T) {
	old, next := strings.Repeat("a", 64), strings.Repeat("b", 64)
	before := Manifest{Lineage: old, Main: strings.Repeat("c", 64), Files: map[string]string{}}
	key, err := vault.NewKey("test password for client only")
	if err != nil {
		t.Fatal(err)
	}
	defer key.Forget()
	main, err := key.Seal("videron.space", "", []byte("main"))
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(main)
	digest := hex.EncodeToString(sum[:])
	dir := t.TempDir()
	for _, kind := range []string{"objects", "revisions"} {
		path, err := HistoryDir(dir, next, kind, true)
		if err != nil {
			t.Fatal(err)
		}
		if err = os.WriteFile(filepath.Join(path, strings.Repeat("d", 64)+".json"), nil, 0600); err != nil {
			t.Fatal(err)
		}
	}
	read := func(_, lineage, kind, id string) ([]byte, error) {
		if kind == "" {
			return bytes.Clone(main), nil
		}
		return key.Seal("videron.space.sync", lineage+"/"+kind+"/"+id, bytes.Repeat([]byte("hidden"), 8192))
	}
	public, err := backupvault.Public(key)
	if err != nil {
		t.Fatal(err)
	}
	wrapped := base64.RawStdEncoding.EncodeToString(public)
	committed := &Manifest{Lineage: next, PreviousLineage: old, Main: digest, Summary: true, Cursor: "next", Files: map[string]string{}}
	managed, empty, unmanaged, missing := BackupPolicy{"managed", 2}, BackupPolicy{"managed", 0}, BackupPolicy{"none", 0}, BackupPolicy{}
	for _, tc := range []struct {
		name            string
		policy, receipt BackupPolicy
		status          int
		after           *Manifest
		want            error
	}{
		{"managed", managed, managed, 204, nil, nil},
		{"no matching backups", empty, empty, 204, nil, nil},
		{"unmanaged", unmanaged, unmanaged, 204, nil, nil},
		{"missing receipt", managed, missing, 204, committed, ErrOffline},
		{"conflicting receipt", managed, unmanaged, 204, committed, ErrOffline},
		{"changed count", managed, empty, 204, committed, ErrOffline},
		{"stale count", managed, missing, 412, nil, ErrChanged},
		{"failed to prepare backups", managed, missing, 507, nil, ErrServerBackups},
		{"interrupted server commit", managed, missing, 503, nil, ErrOffline},
		{"accepted despite lost ack", managed, missing, 502, committed, nil},
		{"unmanaged lost ack", unmanaged, missing, 502, committed, nil},
		{"uncertain", managed, missing, 502, nil, ErrOffline},
	} {
		t.Run(tc.name, func(t *testing.T) {
			server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				switch {
				case r.Method == http.MethodGet && r.URL.Path == "/v1/protect":
					w.Header().Set("X-Videron-Protection", protectwire.Version)
					w.Header().Set("X-Videron-Backups", tc.policy.Mode)
					w.Header().Set("X-Videron-Backup-Count", strconv.Itoa(tc.policy.Count))
					if r.Header.Get("X-Videron-Backup-Key") != "" {
						t.Error("probe disclosed backup key")
					}
					w.WriteHeader(http.StatusNoContent)
				case r.Method == http.MethodPut && r.URL.Path == "/v1/protect":
					if r.Header.Get("X-Videron-Protection") != protectwire.Version || r.Header.Get("X-Videron-Backups") != tc.policy.Mode || r.Header.Get("X-Videron-Backup-Count") != strconv.Itoa(tc.policy.Count) {
						t.Error("upload did not bind negotiated version and policy")
					}
					wantKey := ""
					if tc.policy.Mode == "managed" {
						wantKey = wrapped
					}
					if r.Header.Get("X-Videron-Backup-Key") != wantKey {
						t.Error("wrong public key")
					}
					body, err := io.ReadAll(r.Body)
					if err != nil {
						t.Error(err)
					}
					material := key.ExportUnlockKey()
					defer clear(material)
					if bytes.Contains(body, material[len(material)-32:]) || bytes.Contains(body, []byte("test password for client only")) {
						t.Error("workspace key or password included in upload")
					}
					if tc.receipt != missing {
						w.Header().Set("X-Videron-Backups", tc.receipt.Mode)
						w.Header().Set("X-Videron-Backup-Count", strconv.Itoa(tc.receipt.Count))
					}
					if tc.status == 204 {
						w.Header().Set("X-Videron-Protected", digest)
					}
					w.WriteHeader(tc.status)
				case r.URL.Path == "/v1/index" && tc.after != nil:
					json.NewEncoder(w).Encode(tc.after)
				default:
					http.Error(w, "unavailable", http.StatusServiceUnavailable)
				}
			}))
			defer server.Close()
			p := Profile{Address: server.URL, Lineage: old}
			progress := ""
			mode, err := p.ProtectWithBackups(server.Client(), before, dir, next, read, key, func(step string) { progress = step }, tc.policy)
			if !errors.Is(err, tc.want) || (err == nil && mode != tc.policy.Mode) || (err != nil && mode != "") {
				t.Fatalf("got %q %v, want %v", mode, err, tc.want)
			}
			if (progress == "backups") != (tc.policy.Count > 0) {
				t.Fatal("wrong progress", progress)
			}
		})
	}
}
