package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
)

// A delta is a transfer encoding only. On disk, in the index, and for older
// clients, the revision remains an ordinary self-contained immutable record.
func (s *store) serveDelta(w http.ResponseWriter, r *http.Request) {
	upload := r.Method == http.MethodPut
	if !upload && r.Method != http.MethodGet {
		w.Header().Set("Allow", "GET, PUT")
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	query, err := url.ParseQuery(r.URL.RawQuery)
	lineage := r.Header.Values("X-Videron-Lineage")
	if err != nil || len(query) != 2 || len(query["path"]) != 1 || len(query["base"]) != 1 || len(lineage) != 1 {
		http.Error(w, "two revision paths and one lineage required", http.StatusBadRequest)
		return
	}
	base, baseOK := recordTarget(query.Get("base"))
	next, nextOK := recordTarget(query.Get("path"))
	if !baseOK || !nextOK || base.path == next.path || base.lineage != lineage[0] || next.lineage != lineage[0] ||
		!strings.HasPrefix(base.name, "revisions-") || !strings.HasPrefix(next.name, "revisions-") {
		http.Error(w, "invalid revision pair", http.StatusBadRequest)
		return
	}
	if upload {
		none := r.Header.Values("If-None-Match")
		if len(none) != 1 || none[0] != "*" || len(r.Header.Values("If-Match")) != 0 {
			http.Error(w, "create-only precondition required", http.StatusPreconditionRequired)
			return
		}
	}
	// The catalog transfer lock excludes an in-flight protection migration.
	// Encrypted projects must always use the existing opaque transfer paths.
	s.mu.RLock()
	protected := s.protectionSalt != nil
	s.mu.RUnlock()
	if protected {
		writeDeltaError(w, http.StatusRequestEntityTooLarge)
		return
	}
	source, code := s.readDeltaRevision(base)
	if code != http.StatusOK {
		writeDeltaError(w, code)
		return
	}
	if upload {
		s.putDelta(w, r, next, source)
		return
	}
	data, code := s.readDeltaRevision(next)
	if code != http.StatusOK {
		writeDeltaError(w, code)
		return
	}
	patch := makeRevisionDelta(source, data)
	if patch == nil {
		writeDeltaError(w, http.StatusRequestEntityTooLarge)
		return
	}
	w.Header().Set("X-Videron-Delta", "1")
	w.Header().Set("Content-Type", "application/octet-stream")
	w.Header().Set("Content-Length", strconv.Itoa(len(patch)))
	w.Write(patch)
}

func writeDeltaError(w http.ResponseWriter, code int) {
	if code == http.StatusGone {
		writeGone(w)
		return
	}
	http.Error(w, http.StatusText(code), code)
}

// Check the logical (lineage-bound) record ID as well as the raw SHA-256
// used on the wire. Canonical manifest markers exclude vault envelopes.
func plainRevision(t target, raw []byte) bool {
	if !bytes.HasPrefix(raw, []byte(`{"parents":`)) || !bytes.Contains(raw, []byte(`,"values":`)) ||
		!bytes.Contains(raw, []byte(`,"lists":`)) || !json.Valid(raw) {
		return false
	}
	h := sha256.New()
	io.WriteString(h, t.lineage+"/revisions/")
	h.Write(raw)
	return t.name == "revisions-"+hex.EncodeToString(h.Sum(nil))+".json"
}

func (s *store) readDeltaRevision(t target) ([]byte, int) {
	if err := s.restoreDigest(t.path); err != nil {
		if errors.Is(err, errProjectGone) {
			return nil, http.StatusGone
		}
		return nil, http.StatusInternalServerError
	}
	s.mu.RLock()
	err := s.publicationError()
	digest := s.files[t.path]
	s.mu.RUnlock()
	if errors.Is(err, errProjectGone) {
		return nil, http.StatusGone
	}
	if err != nil {
		return nil, http.StatusInternalServerError
	}
	if digest == "" {
		return nil, http.StatusPreconditionFailed
	}
	f, err := openLogical(s.root, s.packed, t.name)
	if err != nil {
		return nil, http.StatusInternalServerError
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return nil, http.StatusInternalServerError
	}
	if info.Size() <= 0 || info.Size() > maxDeltaRevision {
		return nil, http.StatusRequestEntityTooLarge
	}
	data := make([]byte, int(info.Size()))
	if _, err := io.ReadFull(f, data); err != nil {
		return nil, http.StatusInternalServerError
	}
	actual := sha256.Sum256(data)
	if hex.EncodeToString(actual[:]) != digest {
		return nil, http.StatusPreconditionFailed
	}
	if !plainRevision(t, data) {
		return nil, http.StatusRequestEntityTooLarge
	}
	return data, http.StatusOK
}

func (s *store) putDelta(w http.ResponseWriter, r *http.Request, t target, base []byte) {
	if err := s.restoreDigest(t.path); err != nil {
		writePublicationError(w, err)
		return
	}
	s.mu.RLock()
	status := s.checkPut(r, t)
	s.mu.RUnlock()
	if status != 0 {
		writeDeltaError(w, status)
		return
	}
	patch, err := io.ReadAll(http.MaxBytesReader(w, r.Body, maxDeltaBytes))
	if err != nil {
		s.mu.RLock()
		retired := s.retirement
		s.mu.RUnlock()
		var tooLarge *http.MaxBytesError
		switch {
		case retired != nil:
			writePublicationError(w, retired)
		case errors.As(err, &tooLarge):
			writeDeltaError(w, http.StatusRequestEntityTooLarge)
		default:
			writeDeltaError(w, http.StatusBadRequest)
		}
		return
	}
	data, code := applyRevisionDelta(base, patch)
	if code != http.StatusOK {
		writeDeltaError(w, code)
		return
	}
	if !plainRevision(t, data) {
		writeDeltaError(w, http.StatusPreconditionFailed)
		return
	}
	if r.Context().Err() != nil {
		writeDeltaError(w, http.StatusRequestTimeout)
		return
	}
	// Use a shallow copy to leave the original body available to the
	// retirement hook. Reuse device revalidation, CAS and durability in put.
	full := *r
	full.ContentLength = int64(len(data))
	full.Body = io.NopCloser(bytes.NewReader(data))
	w.Header().Set("X-Videron-Delta", "1")
	s.put(w, &full, t)
}
