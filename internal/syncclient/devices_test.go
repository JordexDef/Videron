package syncclient

import (
	"bytes"
	"errors"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"videron/internal/syncclient/synctest"
	"videron/internal/syncserver"
)

func TestServerDeviceLifecycle(t *testing.T) {
	const password = "temporary sync password for devices"
	s := synctest.NewServer(t, password)
	ctx := t.Context()
	login := func() Profile {
		t.Helper()
		p, err := VerifyCredentials(ctx, s.Addr, password)
		if err != nil || !ValidID(p.DeviceID) || !ValidID(p.Token) || p.Token == p.DeviceID {
			t.Fatal("missing device-specific credential", err)
		}
		return p
	}
	first, second := login(), login()
	if first.DeviceID == second.DeviceID || first.Token == second.Token {
		t.Fatal("independent clients on one host shared credentials")
	}
	c := first.Client()
	defer c.CloseIdleConnections()
	list := func(p Profile, expected int) []Device {
		t.Helper()
		result, err := p.ListDevices(ctx, c)
		if err != nil || len(result) != expected {
			t.Fatalf("device list: count=%d expected=%d err=%v", len(result), expected, err)
		}
		for _, d := range result {
			if d.Current != (p.DeviceID == d.ID) || (!d.Legacy && (d.Name == "" || d.LastSeen <= 0)) {
				t.Fatal("wrong public device information")
			}
		}
		return result
	}
	list(first, 2)
	list(second, 2)
	named := first
	named.ProjectID = strings.Repeat("c", 64)
	list(named, 2) // Device access is server-wide.
	raw, err := os.ReadFile(filepath.Join(s.Dir, "identity.json"))
	if err != nil || bytes.Contains(raw, []byte(first.Token)) || bytes.Contains(raw, []byte(second.Token)) {
		t.Fatal("device bearer in identity file", err)
	}
	resp, err := first.request(c, http.MethodGet, "/v1/devices", nil)
	if err != nil {
		t.Fatal(err)
	}
	body, err := io.ReadAll(resp.Body)
	resp.Body.Close()
	if err != nil || bytes.Contains(body, []byte(first.Token)) || bytes.Contains(body, []byte(second.Token)) ||
		bytes.Contains(body, []byte("digest")) || bytes.Contains(body, []byte("token")) {
		t.Fatal("device list exposed credentials", err)
	}
	if err := first.RevokeDevice(ctx, c, first.DeviceID); !errors.Is(err, ErrDeviceCurrent) {
		t.Fatal("client accepted self-revocation", err)
	}
	if _, err := first.request(c, http.MethodDelete, "/v1/devices/"+first.DeviceID, nil); !errors.Is(err, ErrDeviceCurrent) {
		t.Fatal("server accepted self-revocation", err)
	}
	if err := named.RevokeDevice(ctx, c, "../projects/default"); !errors.Is(err, ErrCode) {
		t.Fatal("accepted invalid device selector", err)
	}
	for range 2 {
		if err := named.RevokeDevice(ctx, c, second.DeviceID); err != nil {
			t.Fatal("revoke not retryable", err)
		}
	}
	check := func(p Profile, want error) {
		t.Helper()
		_, err := p.ManifestSummary(ctx, c)
		if !errors.Is(err, want) {
			t.Fatalf("sync authorization: got %v want %v", err, want)
		}
	}
	check(first, nil)
	check(second, ErrAuth)
	if err := second.RevokeDevice(ctx, c, first.DeviceID); !errors.Is(err, ErrAuth) {
		t.Fatal("revoked client could manage devices", err)
	}
	s.Stop()
	c.CloseIdleConnections()
	s.Start(t)
	check(first, nil)
	check(second, ErrAuth)
	list(first, 1)
	rejoined, err := second.VerifyDevice(ctx, password)
	if err != nil || rejoined.DeviceID == second.DeviceID || rejoined.Token == second.Token {
		t.Fatal("new password proof did not issue a fresh credential", err)
	}
	check(second, ErrAuth)
	check(rejoined, nil)
	list(first, 2)
	s.Stop()
	c.CloseIdleConnections()
	if err = syncserver.RunWithInput([]string{"-set-password", "-data", s.Dir}, strings.NewReader("new server passphrase\n"), io.Discard, io.Discard); err != nil {
		t.Fatal(err)
	}
	s.Start(t)
	check(first, ErrAuth)
	check(rejoined, ErrAuth)
}

func TestServerLegacyDeviceUpgrade(t *testing.T) {
	const password = "old server passphrase"
	s := synctest.NewServer(t, password)
	ctx := t.Context()
	legacy, err := ParsePairCode(s.Code)
	if err != nil {
		t.Fatal(err)
	}
	c := legacy.Client()
	defer c.CloseIdleConnections()
	if _, err := legacy.ManifestSummary(ctx, c); err != nil {
		t.Fatal("older clients must retain sync", err)
	}
	if _, err := legacy.ListDevices(ctx, c); !errors.Is(err, ErrDeviceRelogin) {
		t.Fatal("shared pairing used for management", err)
	}
	legacy.ProjectID = strings.Repeat("d", 64)
	legacy.Lineage = strings.Repeat("e", 64)
	legacy.ProjectName = "Existing project"
	legacy.ManualConnect = true
	legacy.SyncedHead = "known-revision"
	bad := legacy
	bad.Pin = strings.Repeat("f", 64)
	if _, err := bad.VerifyDevice(ctx, password); !errors.Is(err, ErrCert) {
		t.Fatal("accepted a changed server identity", err)
	}
	upgraded, err := legacy.VerifyDevice(ctx, password)
	if err != nil || upgraded.Token == legacy.Token || upgraded.ProjectID != legacy.ProjectID ||
		upgraded.Lineage != legacy.Lineage || upgraded.ProjectName != legacy.ProjectName ||
		!upgraded.ManualConnect || upgraded.SyncedHead != legacy.SyncedHead {
		t.Fatal("upgrade lost the working copy identity or reused the shared token", err)
	}
	grants, err := upgraded.ListDevices(ctx, c)
	if err != nil || len(grants) != 2 || !grants[1].Legacy || grants[1].Current {
		t.Fatal("shared credentials not represented as one legacy entry", err)
	}
	if err := legacy.RevokeDevice(ctx, c, upgraded.DeviceID); !errors.Is(err, ErrDeviceRelogin) {
		t.Fatal("legacy pairing could manage devices", err)
	}
	if err := upgraded.RevokeDevice(ctx, c, grants[1].ID); err != nil {
		t.Fatal(err)
	}
	if _, err := legacy.ListDevices(ctx, c); !errors.Is(err, ErrAuth) {
		t.Fatal("legacy grant still accepted", err)
	}
	if grants, err := upgraded.ListDevices(ctx, c); err != nil || len(grants) != 1 || !grants[0].Current {
		t.Fatal("upgrade could not survive legacy grant revocation", err)
	}
}
