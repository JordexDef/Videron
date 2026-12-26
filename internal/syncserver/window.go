package syncserver

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strconv"
	"strings"
	"sync"

	"videron/internal/projectbackup"
)

const (
	windowDepth      = 64
	maxWindowRequest = 16 << 20
	maxWindowBytes   = projectbackup.MaxWindowBytes
	windowName       = projectbackup.Window
)

// The authenticated client can inspect the graph inside encrypted records.
// The relay enforces scope, immutable identities, a closed retired DAG and an
// exact snapshot precondition. It never infers unused objects by age or size.
type historyWindow struct {
	Lineage string              `json:"lineage"`
	Version string              `json:"version"`
	Retired map[string][]string `json:"retired"`
	Pending *pendingWindow      `json:"pending,omitempty"`
}

type windowCut struct {
	Lineage     string              `json:"lineage"`
	Main        string              `json:"main"`
	IndexCursor string              `json:"indexCursor"`
	Head        string              `json:"head"`
	Retire      map[string][]string `json:"retire"`
	Objects     []string            `json:"objects"`
}

type windowReceipt struct {
	Version     string `json:"version"`
	IndexCursor string `json:"indexCursor"`
	Cursor      string `json:"cursor"`
}

// encoding/json normally accepts duplicate keys (also in maps) and matches
// struct fields case-insensitively. Require one exact key per field here.
func windowObject(d *json.Decoder, field func(string) bool) bool {
	if start, err := d.Token(); err != nil || start != json.Delim('{') {
		return false
	}
	for d.More() {
		key, err := d.Token()
		name, ok := key.(string)
		if err != nil || !ok || !field(name) {
			return false
		}
	}
	end, err := d.Token()
	return err == nil && end == json.Delim('}')
}

func parseWindowCut(raw []byte) (windowCut, bool) {
	var c windowCut
	d := json.NewDecoder(bytes.NewReader(raw))
	fields := map[string]any{"lineage": &c.Lineage, "main": &c.Main, "indexCursor": &c.IndexCursor, "head": &c.Head, "objects": &c.Objects, "retire": nil}
	ok := windowObject(d, func(name string) bool {
		dst, known := fields[name]
		if !known {
			return false
		}
		delete(fields, name)
		if name != "retire" {
			return d.Decode(dst) == nil
		}
		c.Retire = make(map[string][]string)
		return windowObject(d, func(id string) bool {
			var parents []string
			if !hexID.MatchString(id) || c.Retire[id] != nil || d.Decode(&parents) != nil || parents == nil || len(parents) > 2 {
				return false
			}
			c.Retire[id] = parents
			return true
		})
	})
	return c, ok && len(fields) == 0 && d.Decode(new(any)) == io.EOF && hexID.MatchString(c.Lineage) && hexID.MatchString(c.Head) && hexID.MatchString(c.Main) && len(c.Retire) > 0 && c.Objects != nil && c.IndexCursor != ""
}

func (s *store) currentWindow(r *http.Request) bool {
	flags := r.Header.Values("X-Videron-Window")
	v := r.Header.Values("X-Videron-Window-Version")
	return len(flags) == 1 && flags[0] == "1" && ((len(v) == 0 && s.window.Version == "") || (len(v) == 1 && v[0] == s.window.Version))
}

// Called under s.mu by all write paths, including delta and batch uploads.
func (s *store) windowAllowsPut(r *http.Request, t target) bool {
	if !s.currentWindow(r) || t.main {
		return false
	}
	id, rev := strings.CutPrefix(t.name, "revisions-")
	return !rev || s.window.Retired[strings.TrimSuffix(id, ".json")] == nil
}

// A shared pairing credential cannot authorize permanent retirement. A
// revoked device also has to pass beginDeviceCommit after streaming the body.
func windowOwner(r *http.Request) bool {
	a, _ := r.Context().Value(deviceAccessKey{}).(*deviceAccess)
	if a == nil {
		// The standalone service uses a static owner token.
		return true
	}
	d := a.registry
	d.mu.Lock()
	defer d.mu.Unlock()
	return a.id != d.id.legacyID()
}

func (s *store) serveWindow(w http.ResponseWriter, r *http.Request, transfers *sync.RWMutex) {
	w.Header().Set("X-Videron-Window", "1")
	switch r.Method {
	case http.MethodGet:
		s.mu.RLock()
		err := s.publicationError()
		result := s.windowSince(r.URL.Query().Get("since"))
		s.mu.RUnlock()
		if err != nil {
			writePublicationError(w, err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		// Avoid an extra newline at the shared 32 MiB metadata limit.
		raw, _ := json.Marshal(result)
		_, _ = w.Write(raw)
		return
	case http.MethodPost:
	default:
		w.Header().Set("Allow", "GET, POST")
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	if !windowOwner(r) {
		http.Error(w, "owner required", http.StatusForbidden)
		return
	}
	raw, err := io.ReadAll(http.MaxBytesReader(w, r.Body, maxWindowRequest))
	if err != nil {
		var limit *http.MaxBytesError
		if errors.As(err, &limit) {
			http.Error(w, "window too large", http.StatusRequestEntityTooLarge)
			return
		}
		http.Error(w, "invalid window", http.StatusBadRequest)
		return
	}
	cut, ok := parseWindowCut(raw)
	lineage := r.Header.Values("X-Videron-Lineage")
	if !ok || r.URL.RawQuery != "" || len(lineage) > 1 || (len(lineage) == 1 && lineage[0] != cut.Lineage) {
		http.Error(w, "invalid window", http.StatusBadRequest)
		return
	}
	receipt, status := s.commitWindow(r, transfers, cut)
	if status != http.StatusOK {
		if status == http.StatusGone {
			writeGone(w)
			return
		}
		http.Error(w, http.StatusText(status), status)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(receipt)
}

func (s *store) commitWindow(r *http.Request, transfers *sync.RWMutex, c windowCut) (windowReceipt, int) {
	var empty windowReceipt
	// Don't block deletion or a long-running download. Retry after the next sync.
	if !transfers.TryLock() {
		return empty, http.StatusConflict
	}
	defer transfers.Unlock()
	finish, ok := beginDeviceCommit(r)
	if !ok {
		return empty, http.StatusUnauthorized
	}
	defer finish()
	s.mu.Lock()
	defer s.mu.Unlock()
	if err := s.publicationError(); err != nil {
		if errors.Is(err, errProjectGone) {
			return empty, http.StatusGone
		}
		return empty, http.StatusInternalServerError
	}
	if !s.currentWindow(r) || c.Lineage != s.lineage || c.Main != s.main || c.IndexCursor != s.indexEpoch+"."+strconv.Itoa(len(s.paths)) {
		return empty, http.StatusConflict
	}
	next, err := s.planWindow(c)
	if errors.Is(err, errInvalidWindow) {
		return empty, http.StatusBadRequest
	}
	if err != nil {
		return empty, http.StatusInternalServerError
	}
	if r.Context().Err() != nil {
		return empty, http.StatusConflict
	}
	if err = s.persistWindow(next); err != nil {
		return empty, http.StatusInternalServerError
	}
	if err = s.finishWindow(next, c.Retire); err != nil {
		// The journal is committed. Reject later reads and mutations until
		// reopening can finish the interrupted retirement.
		s.retirement = err
		return empty, http.StatusInternalServerError
	}
	return windowReceipt{s.window.Version, s.indexEpoch + "." + strconv.Itoa(len(s.paths)), s.cursor}, http.StatusOK
}
