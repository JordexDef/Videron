package syncserver

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"videron/internal/syncauth"
)

func TestLegacySharedGrantsAndOldClientEnrollment(t *testing.T) {
	root := testRoot(t)
	const password = "temporary enrollment password"
	if err := RunWithInput([]string{"-set-password", "-data", root.Name()}, strings.NewReader(password+"\n"), io.Discard, io.Discard); err != nil {
		t.Fatal(err)
	}
	id, err := loadIdentity(root)
	if err != nil {
		t.Fatal(err)
	}
	// Reproduce a pre-registry identity and both shared grants.
	id.Devices = nil
	if err := id.save(root); err != nil {
		t.Fatal(err)
	}
	open := func() *service {
		t.Helper()
		existing, err := loadIdentity(root)
		if err != nil {
			t.Fatal(err)
		}
		enroll, err := existing.enrollment()
		if err != nil {
			t.Fatal(err)
		}
		devices, err := openDeviceRegistry(root, existing)
		if err != nil {
			t.Fatal(err)
		}
		return &service{store: openTestStore(t, testRoot(t)), devices: devices, enrollment: enroll}
	}
	h := open()
	check := func(token string, status int) {
		t.Helper()
		r := httptest.NewRequest(http.MethodGet, "https://host/v1/index", nil)
		r.Header.Set("Authorization", "Bearer "+token)
		w := httptest.NewRecorder()
		h.ServeHTTP(w, r)
		if w.Code != status {
			t.Fatalf("got %d expected %d for sync", w.Code, status)
		}
	}
	if grants := h.devices.list(""); len(grants) != 1 || !grants[0].Legacy || grants[0].LastSeen != 0 {
		t.Fatal("older shared credentials not reported before first use")
	}
	check(id.Token, 200)
	check(id.Password.Token, 200)
	// An older client sends only the original proof and understands just the
	// token field. It still gets a dedicated grant, never the old shared one.
	oldLogin := func() string {
		t.Helper()
		legacy, first, err := syncauth.Begin(password)
		if err != nil {
			t.Fatal(err)
		}
		defer legacy.Close()
		post := func(route string, message authMessage, result any) {
			t.Helper()
			body, _ := json.Marshal(message)
			request := httptest.NewRequest("POST", "https://host/v1/auth/"+route, bytes.NewReader(body))
			w := httptest.NewRecorder()
			h.ServeHTTP(w, request)
			if w.Code != 200 || json.Unmarshal(w.Body.Bytes(), result) != nil {
				t.Fatal("legacy login failed", route, w.Code)
			}
		}
		var reply authMessage
		post("start", authMessage{Message: first}, &reply)
		reply.Message, err = legacy.Finish(reply.Message, id.pin())
		if err != nil {
			t.Fatal(err)
		}
		var credentials struct{ Token string }
		post("finish", reply, &credentials)
		if !hexID.MatchString(credentials.Token) || credentials.Token == id.Password.Token || credentials.Token == id.Token {
			t.Fatal("old client received a shared grant")
		}
		return credentials.Token
	}
	owner := oldLogin()
	check(owner, 200)
	r := httptest.NewRequest("DELETE", "https://host/v1/devices/"+id.legacyID(), nil)
	r.Header.Set("Authorization", "Bearer "+owner)
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	if w.Code != 204 {
		t.Fatal("could not retire shared credentials", w.Code)
	}
	for range 2 {
		check(id.Token, 401)
		check(id.Password.Token, 401)
		check(owner, 200)
		if len(h.devices.list("")) != 1 {
			t.Fatal("legacy grant reappeared without a new pairing")
		}
		h = open()
	}
	other := oldLogin()
	if owner == other || other == h.devices.id.Token || other == h.devices.id.Password.Token {
		t.Fatal("older client received an existing credential")
	}
	check(other, 200)
	check(id.Token, 401)
	check(id.Password.Token, 401)
}

func TestDeviceActivityAndGrantReuse(t *testing.T) {
	root := testRoot(t)
	id, err := newIdentity()
	if err != nil {
		t.Fatal(err)
	}
	d, err := openDeviceRegistry(root, id)
	if err != nil {
		t.Fatal(err)
	}
	owner, err := d.register("unsafe\u202e name", "")
	if err != nil || d.list(owner.DeviceID)[0].Name != "Videron" {
		t.Fatal("untrusted display name was not replaced", err)
	}
	again, err := d.register("Office", owner.Token)
	if err != nil || again != owner || len(d.list("")) != 1 || d.list("")[0].Name != "Office" {
		t.Fatal("valid token could not identify an existing installation", err)
	}
	public, err := d.register("Office", owner.DeviceID)
	if err != nil || public.DeviceID == owner.DeviceID || public.Token == owner.Token {
		t.Fatal("registration lookup accepted a device ID", err)
	}
	if d.authenticate(owner.DeviceID, time.Now()) != nil || d.authenticate(deviceDigest(owner.Token), time.Now()) != nil {
		t.Fatal("device ID or stored digest could authorize a request")
	}
	before := d.list("")[0].LastSeen
	now := d.lastSave.Add(time.Minute)
	if d.authenticate(owner.Token, now) == nil || d.list("")[0].LastSeen != now.UnixMilli() {
		t.Fatal("activity was not updated in the live list")
	}
	saved, err := loadIdentity(root)
	if err != nil || saved.Devices.Entries[0].LastSeen != before {
		t.Fatal("frequent sync requests caused identity file writes", err)
	}
	now = now.Add(deviceSeenInterval)
	d.authenticate(owner.Token, now)
	saved, err = loadIdentity(root)
	if err != nil || saved.Devices.Entries[0].LastSeen != now.UnixMilli() {
		t.Fatal("activity was not checkpointed", err)
	}
}

type duringDeviceUpload func([]byte) (int, error)

func (fn duringDeviceUpload) Read(buf []byte) (int, error) { return fn(buf) }

func TestDeviceRevocationDuringUpload(t *testing.T) {
	id, err := newIdentity()
	if err != nil {
		t.Fatal(err)
	}
	d, err := openDeviceRegistry(testRoot(t), id)
	if err != nil {
		t.Fatal(err)
	}
	owner, err := d.register("Owner", "")
	if err != nil {
		t.Fatal(err)
	}
	other, err := d.register("Other", "")
	if err != nil {
		t.Fatal(err)
	}
	h := &service{store: openTestStore(t, testRoot(t)), devices: d}
	call := func(method, url string, body io.Reader, token string) int {
		r := httptest.NewRequest(method, url, body)
		r.Header.Set("Authorization", "Bearer "+token)
		r.Header.Set("X-Videron-Lineage", strings.Repeat("c", 64))
		r.Header.Set("If-None-Match", "*")
		w := httptest.NewRecorder()
		h.ServeHTTP(w, r)
		return w.Code
	}
	if call("GET", "http://host/v1/devices", nil, owner.Token) != 401 {
		t.Fatal("device list allowed without TLS")
	}
	revoked := false
	body := duringDeviceUpload(func(buf []byte) (int, error) {
		if call("DELETE", "https://host/v1/devices/"+other.DeviceID, nil, owner.Token) != 204 {
			t.Fatal("could not revoke a stalled upload")
		}
		revoked = true
		return copy(buf, "late data"), io.EOF
	})
	if status := call("PUT", "https://host/v1/main", body, other.Token); !revoked || status != 401 || h.store.main != "" {
		t.Fatal("late upload was not rejected", revoked, status)
	}
	if status := call("PUT", "https://host/v1/main", strings.NewReader("owner data"), owner.Token); status != 204 {
		t.Fatal("unrelated device blocked", status)
	}
}
