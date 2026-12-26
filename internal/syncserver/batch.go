package syncserver

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"slices"
	"strconv"
	"strings"
)

// v1/batch transfers immutable history only. Large records continue to use
// v1/file. The size limit includes framing, not just the record contents.
const (
	maxBatchRecords = 128
	maxBatchBytes   = 4 << 20
	maxPathRequest  = 64 << 10
)

type batchRecord struct {
	target
	data []byte
}

func (s *store) serveBatch(w http.ResponseWriter, r *http.Request) {
	upload := r.Method == http.MethodPut
	if !upload && r.Method != http.MethodPost {
		w.Header().Set("Allow", "POST, PUT")
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	lineage := r.Header.Values("X-Videron-Lineage")
	if (upload && len(lineage) != 1) || len(lineage) > 1 || (len(lineage) == 1 && !hexID.MatchString(lineage[0])) {
		http.Error(w, "invalid space lineage", http.StatusBadRequest)
		return
	}
	limit := int64(maxPathRequest)
	if upload {
		none := r.Header.Values("If-None-Match")
		if len(none) != 1 || none[0] != "*" || len(r.Header.Values("If-Match")) != 0 {
			http.Error(w, "create-only precondition required", http.StatusPreconditionRequired)
			return
		}
		limit = maxBatchBytes
	}
	raw, err := io.ReadAll(http.MaxBytesReader(w, r.Body, limit))
	if err != nil {
		s.mu.RLock()
		retired := s.retirement
		s.mu.RUnlock()
		var tooLarge *http.MaxBytesError
		switch {
		case retired != nil:
			writePublicationError(w, retired)
		case errors.As(err, &tooLarge):
			http.Error(w, "batch too large", http.StatusRequestEntityTooLarge)
		default:
			http.Error(w, "cannot read batch", http.StatusBadRequest)
		}
		return
	}
	layout := r.Header.Values("X-Videron-Layout")
	if len(layout) > 0 {
		if !upload || len(layout) != 1 || layout[0] != "1" || !bytes.HasPrefix(raw, []byte(layoutPrefix)) {
			http.Error(w, "invalid layout batch", http.StatusBadRequest)
			return
		}
		raw = raw[len(layoutPrefix):]
	}
	records, status := parseBatch(raw, upload, r.Header.Get("X-Videron-Lineage"))
	if status != http.StatusOK {
		http.Error(w, http.StatusText(status), status)
		return
	}
	if len(layout) != 0 {
		if status = s.expandLayouts(r, records); status != http.StatusOK {
			writeDeltaError(w, status)
			return
		}
	}
	for _, rec := range records {
		if err := s.restoreDigest(rec.path); err != nil {
			writePublicationError(w, err)
			return
		}
	}
	var body []byte
	if upload {
		body, status = s.uploadBatch(r, records)
	} else {
		body, status = s.downloadBatch(r, records)
	}
	if status == http.StatusGone {
		writeGone(w)
		return
	}
	if status != http.StatusOK {
		http.Error(w, http.StatusText(status), status)
		return
	}
	w.Header().Set("X-Videron-Batch", "1")
	w.Header().Set("Content-Type", "application/octet-stream")
	w.Header().Set("Content-Length", strconv.Itoa(len(body)))
	w.Write(body)
}

// Both binary messages use big-endian uint32 lengths. PUT repeats path,
// data pairs. POST accepts {"paths":[...]} and returns data in that order.
func takeBatchField(raw *[]byte) ([]byte, bool) {
	if len(*raw) < 4 {
		return nil, false
	}
	n := binary.BigEndian.Uint32(*raw)
	*raw = (*raw)[4:]
	if n == 0 || uint64(n) > uint64(len(*raw)) {
		return nil, false
	}
	field := (*raw)[:n]
	*raw = (*raw)[n:]
	return field, true
}

func parseBatch(raw []byte, upload bool, lineage string) ([]batchRecord, int) {
	var records []batchRecord
	seen := make(map[string]bool)
	add := func(path string, data []byte) bool {
		t, ok := recordTarget(path)
		if !ok || seen[path] || (lineage != "" && t.lineage != lineage) {
			return false
		}
		lineage = t.lineage
		seen[path] = true
		records = append(records, batchRecord{t, data})
		return true
	}
	if upload {
		for len(raw) != 0 {
			if len(records) == maxBatchRecords {
				return nil, http.StatusRequestEntityTooLarge
			}
			path, ok := takeBatchField(&raw)
			if !ok || len(path) > 2*64+len(".videron-sync//revisions/.json") {
				return nil, http.StatusBadRequest
			}
			data, ok := takeBatchField(&raw)
			if !ok || !add(string(path), data) {
				return nil, http.StatusBadRequest
			}
		}
	} else {
		dec := json.NewDecoder(bytes.NewReader(raw))
		start, _ := dec.Token()
		key, _ := dec.Token()
		var paths []string
		if start != json.Delim('{') || key != "paths" || dec.Decode(&paths) != nil {
			return nil, http.StatusBadRequest
		}
		if end, _ := dec.Token(); end != json.Delim('}') || dec.Decode(new(any)) != io.EOF {
			return nil, http.StatusBadRequest
		}
		if len(paths) > maxBatchRecords {
			return nil, http.StatusRequestEntityTooLarge
		}
		for _, path := range paths {
			if !add(path, nil) {
				return nil, http.StatusBadRequest
			}
		}
	}
	if len(records) == 0 {
		return nil, http.StatusBadRequest
	}
	return records, http.StatusOK
}

func (s *store) downloadBatch(r *http.Request, records []batchRecord) ([]byte, int) {
	// Buffer the bounded reply so a stale index or an oversized final record
	// can still return a single error instead of a partial successful reply.
	var body []byte
	for _, rec := range records {
		if r.Context().Err() != nil {
			return nil, http.StatusRequestTimeout
		}
		s.mu.RLock()
		err := s.publicationError()
		found := s.lineage == rec.lineage && s.files[rec.path] != ""
		s.mu.RUnlock()
		if errors.Is(err, errProjectGone) {
			return nil, http.StatusGone
		}
		if err != nil {
			return nil, http.StatusInternalServerError
		}
		if !found {
			return nil, http.StatusPreconditionFailed
		}
		f, err := openLogical(s.root, s.packed, rec.name)
		if err != nil {
			return nil, http.StatusInternalServerError
		}
		info, err := f.Stat()
		if err != nil || info.Size() <= 0 {
			f.Close()
			return nil, http.StatusInternalServerError
		}
		if info.Size() > int64(maxBatchBytes-len(body)-4) {
			f.Close()
			return nil, http.StatusRequestEntityTooLarge
		}
		body = binary.BigEndian.AppendUint32(body, uint32(info.Size()))
		start := len(body)
		body = slices.Grow(body, int(info.Size()))[:start+int(info.Size())]
		_, err = io.ReadFull(f, body[start:])
		f.Close()
		if err != nil {
			return nil, http.StatusInternalServerError
		}
	}
	return body, http.StatusOK
}

type stagedBatchRecord struct {
	target
	source, hash string
}

func (s *store) uploadBatch(r *http.Request, records []batchRecord) ([]byte, int) {
	// Validate the full request, including the protection policy, before
	// publishing any file. Network or disk interruption during publication is
	// recoverable by repeating the request. Existing entries are never replaced.
	staged := make([]stagedBatchRecord, len(records))
	for i, rec := range records {
		staged[i].target = rec.target
		if r.Context().Err() != nil {
			return nil, http.StatusRequestTimeout
		}
		s.mu.RLock()
		status := s.checkPut(r, rec.target)
		s.mu.RUnlock()
		if status == http.StatusPreconditionFailed {
			continue
		}
		if status != 0 {
			return nil, status
		}
		name, hash, err := stageFile(s.root, bytes.NewReader(rec.data))
		if err != nil {
			return nil, http.StatusInternalServerError
		}
		defer s.root.Remove(name)
		if _, ok := s.checkProtection(name, hash, false); !ok {
			return nil, http.StatusConflict
		}
		staged[i].source, staged[i].hash = name, hash
	}
	finish, allowed := beginDeviceCommit(r)
	if !allowed {
		return nil, http.StatusUnauthorized
	}
	defer finish()
	s.mu.Lock()
	defer s.mu.Unlock()
	result := make([]byte, len(records))
	// A mixed request can arrive in either order. Objects must be durable
	// before a revision becomes visible, but replies remain in request order.
	for _, revisions := range []bool{false, true} {
		if status := s.publishBatchGroupLocked(r, staged, revisions, result); status != http.StatusOK {
			return nil, status
		}
	}
	return result, http.StatusOK
}

func (s *store) publishBatchGroupLocked(r *http.Request, staged []stagedBatchRecord, revisions bool, result []byte) (status int) {
	// A failed rename or cancellation may follow a successful prefix. Flush
	// that prefix before unlocking. A failed barrier stays pending and gates
	// subsequent reads and writes until the existing retry mechanism succeeds.
	changed := false
	defer func() {
		if !changed {
			return
		}
		if revisions {
			s.announce()
		}
		if err := s.durability.publish(s.root, "."); err != nil {
			status = http.StatusInternalServerError
		}
	}()
	for i, file := range staged {
		if strings.HasPrefix(file.name, "revisions-") != revisions {
			continue
		}
		if r.Context().Err() != nil {
			return http.StatusRequestTimeout
		}
		if code := s.checkPut(r, file.target); code != 0 {
			if code == http.StatusPreconditionFailed {
				continue // Already present, possibly published during staging.
			}
			return code
		}
		if file.source == "" {
			return http.StatusConflict
		}
		if err := s.installUploadLocked(file.target, file.source, file.hash, nil); err != nil {
			return http.StatusInternalServerError
		}
		changed = true
		result[i] = 1
	}
	return http.StatusOK
}
