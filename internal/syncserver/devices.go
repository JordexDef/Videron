package syncserver

import (
	"context"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"os"
	"slices"
	"strings"
	"sync"
	"time"
	"unicode"
)

// Keep the registry and the server identity in the same atomic transaction.
// The ID shown to clients is random and unrelated to the bearer or its digest.
type deviceState struct {
	Entries        []storedDevice `json:"entries,omitempty"`
	Legacy         bool           `json:"legacy,omitempty"`
	LegacyLastSeen int64          `json:"legacyLastSeen,omitempty"`
}

type storedDevice struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	Digest   string `json:"digest"`
	LastSeen int64  `json:"lastSeen"`
}

type deviceCredential struct {
	Token    string `json:"token"`
	DeviceID string `json:"deviceId,omitempty"`
}

type publicDevice struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	LastSeen int64  `json:"lastSeen"`
	Current  bool   `json:"current"`
	Legacy   bool   `json:"legacy"`
}

const (
	maxDevices         = 80
	deviceSeenInterval = 10 * time.Minute
)

type deviceRegistry struct {
	root *os.Root
	mu   sync.Mutex
	id   *identity
	// Each admitted request carries a reference to the current grant. A
	// revoke drops it before waiting for already-committing writes to end.
	grants   map[string]*sync.WaitGroup
	lastSave time.Time
}

func deviceName(name string) string {
	name = strings.TrimSpace(name)
	if len(name) > 80 || !validProjectName(name) || strings.ContainsFunc(name, func(r rune) bool { return !unicode.IsPrint(r) }) {
		return "Videron"
	}
	return name
}

func deviceDigest(token string) string {
	sum := sha256.Sum256([]byte(token))
	return hex.EncodeToString(sum[:])
}

func (id *identity) legacyID() string { return deviceDigest("legacy:" + id.Token) }

func openDeviceRegistry(root *os.Root, id *identity) (*deviceRegistry, error) {
	if id.Devices == nil {
		// Pre-device releases handed out shared credentials. Their holders
		// cannot be identified separately or inferred from recent traffic.
		id.Devices = &deviceState{Legacy: true}
	}
	reg := &deviceRegistry{root: root, id: id, grants: make(map[string]*sync.WaitGroup)}
	reg.grants[id.legacyID()] = new(sync.WaitGroup)
	digests := make(map[string]bool)
	for _, d := range id.Devices.Entries {
		if !hexID.MatchString(d.ID) || !hexID.MatchString(d.Digest) || reg.grants[d.ID] != nil || digests[d.Digest] ||
			deviceName(d.Name) != d.Name || d.LastSeen <= 0 || len(id.Devices.Entries) > maxDevices {
			return nil, errors.New("invalid device registry in identity.json")
		}
		reg.grants[d.ID] = new(sync.WaitGroup)
		digests[d.Digest] = true
	}
	return reg, nil
}

func (d *deviceRegistry) clone() *identity {
	id := *d.id
	state := *id.Devices
	state.Entries = slices.Clone(state.Entries)
	id.Devices = &state
	return &id
}

func (d *deviceRegistry) save(next *identity, publish func()) error {
	return next.saveAndPublish(d.root, func() {
		d.id = next
		d.lastSave = time.Now()
		if publish != nil {
			publish()
		}
	})
}

func (d *deviceRegistry) find(token string) int {
	if !hexID.MatchString(token) {
		return -1
	}
	digest := deviceDigest(token)
	return slices.IndexFunc(d.id.Devices.Entries, func(item storedDevice) bool {
		return subtle.ConstantTimeCompare([]byte(item.Digest), []byte(digest)) == 1
	})
}

// Called only after a fresh password proof. Reuse an installation's grant
// across projects only on proof of possession, never by hostname or public ID.
func (d *deviceRegistry) register(name, previous string) (deviceCredential, error) {
	d.mu.Lock()
	defer d.mu.Unlock()
	next := d.clone()
	now := time.Now().UnixMilli()
	if index := d.find(previous); index >= 0 {
		entry := &next.Devices.Entries[index]
		entry.Name, entry.LastSeen = deviceName(name), now
		return deviceCredential{Token: previous, DeviceID: entry.ID}, d.save(next, nil)
	}
	if len(next.Devices.Entries) >= maxDevices {
		return deviceCredential{}, errors.New("device limit reached")
	}
	result := deviceCredential{Token: newBearer(), DeviceID: newBearer()}
	next.Devices.Entries = append(next.Devices.Entries, storedDevice{
		ID: result.DeviceID, Name: deviceName(name), Digest: deviceDigest(result.Token), LastSeen: now,
	})
	err := d.save(next, func() { d.grants[result.DeviceID] = new(sync.WaitGroup) })
	return result, err
}

type deviceAccess struct {
	registry *deviceRegistry
	id       string
	grant    *sync.WaitGroup
}

type deviceAccessKey struct{}

func (d *deviceRegistry) authenticate(token string, now time.Time) *deviceAccess {
	if !hexID.MatchString(token) {
		return nil
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	state := d.id.Devices
	var id string
	firstLegacy := false
	if index := d.find(token); index >= 0 {
		entry := &state.Entries[index]
		id, entry.LastSeen = entry.ID, now.UnixMilli()
	} else {
		shared := subtle.ConstantTimeCompare([]byte(token), []byte(d.id.Token))
		if d.id.Password != nil {
			shared |= subtle.ConstantTimeCompare([]byte(token), []byte(d.id.Password.Token))
		}
		if shared != 1 {
			return nil
		}
		id = d.id.legacyID()
		firstLegacy = !state.Legacy
		state.Legacy, state.LegacyLastSeen = true, now.UnixMilli()
	}
	// A live list is current. Flush activity for all devices together, and
	// don't block sync on an unsuccessful timestamp-only write.
	if firstLegacy || now.Sub(d.lastSave) >= deviceSeenInterval {
		_ = d.id.save(d.root)
		d.lastSave = now
	}
	return &deviceAccess{registry: d, id: id, grant: d.grants[id]}
}

// A credential can be revoked while a large request is being streamed. Admit
// only the short publish phase, without holding the registry mutex over disk
// I/O, catalog retirement or other clients' network transfers.
func beginDeviceCommit(r *http.Request) (func(), bool) {
	access, _ := r.Context().Value(deviceAccessKey{}).(*deviceAccess)
	if access == nil {
		return func() {}, true
	}
	d := access.registry
	d.mu.Lock()
	defer d.mu.Unlock()
	if access.grant == nil || d.grants[access.id] != access.grant {
		return nil, false
	}
	access.grant.Add(1)
	return access.grant.Done, true
}

func (d *deviceRegistry) authorize(r *http.Request, token string) (*http.Request, bool) {
	if r.TLS == nil {
		return r, false
	}
	access := d.authenticate(token, time.Now())
	if access == nil {
		return r, false
	}
	return r.WithContext(context.WithValue(r.Context(), deviceAccessKey{}, access)), true
}

func (d *deviceRegistry) list(current string) []publicDevice {
	entries := d.id.Devices.Entries
	result := make([]publicDevice, 0, len(entries)+1)
	for _, item := range entries {
		result = append(result, publicDevice{ID: item.ID, Name: item.Name, LastSeen: item.LastSeen, Current: item.ID == current})
	}
	if d.id.Devices.Legacy {
		result = append(result, publicDevice{ID: d.id.legacyID(), LastSeen: d.id.Devices.LegacyLastSeen, Legacy: true})
	}
	return result
}

func (d *deviceRegistry) revoke(id string) error {
	if d.grants[id] == nil {
		return nil // Idempotent retry.
	}
	next := d.clone()
	if id == next.legacyID() {
		next.Token = newBearer()
		if next.Password != nil {
			password := *next.Password
			password.Token = newBearer()
			next.Password = &password
		}
		next.Devices.Legacy, next.Devices.LegacyLastSeen = false, 0
	} else {
		next.Devices.Entries = slices.DeleteFunc(next.Devices.Entries, func(item storedDevice) bool { return item.ID == id })
	}
	return d.save(next, func() {
		delete(d.grants, id)
		if d.grants[next.legacyID()] == nil {
			d.grants[next.legacyID()] = new(sync.WaitGroup)
		}
	})
}

func (d *deviceRegistry) serve(w http.ResponseWriter, r *http.Request, target string) {
	method := http.MethodGet
	if target != "" {
		method = http.MethodDelete
	}
	if r.Method != method {
		w.Header().Set("Allow", method)
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	access := r.Context().Value(deviceAccessKey{}).(*deviceAccess)
	d.mu.Lock()
	switch {
	case access.grant == nil || d.grants[access.id] != access.grant:
		d.mu.Unlock()
		http.Error(w, "authentication required", http.StatusUnauthorized)
	case access.id == d.id.legacyID():
		d.mu.Unlock()
		http.Error(w, "device login required", http.StatusForbidden)
	case target == "":
		items := d.list(access.id)
		d.mu.Unlock()
		w.Header().Set("Content-Type", "application/json")
		json.NewEncoder(w).Encode(items)
	case access.id == target:
		d.mu.Unlock()
		http.Error(w, "cannot revoke current device", http.StatusConflict)
	default:
		pending := d.grants[target]
		err := d.revoke(target)
		d.mu.Unlock()
		if err != nil {
			http.Error(w, "cannot revoke device", http.StatusInternalServerError)
			return
		}
		if pending != nil {
			pending.Wait()
		}
		w.WriteHeader(http.StatusNoContent)
	}
}
