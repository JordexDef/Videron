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
	records, status := parseBatch(raw, upload, r.Header.Get("X-Videron-Lineage"))
	if status != http.StatusOK {
		http.Error(w, http.StatusText(status), status)
		return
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
		f, err := regularFile(s.root, rec.name)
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

func (s *store) uploadBatch(r *http.Request, records []batchRecord) ([]byte, int) {
	// Validate the full request, including the protection policy, before
	// publishing any file. Network or disk interruption during publication is
	// recoverable by repeating the request. Existing entries are never replaced.
	type upload struct{ name, hash string }
	staged := make([]upload, len(records))
	for i, rec := range records {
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
		staged[i] = upload{name, hash}
	}
	result := make([]byte, len(records))
	for i, file := range staged {
		if file.name == "" {
			continue
		}
		if r.Context().Err() != nil {
			return nil, http.StatusRequestTimeout
		}
		switch status, _ := s.publishUpload(r, records[i].target, file.name, file.hash, nil); status {
		case http.StatusNoContent:
			result[i] = 1
		case http.StatusPreconditionFailed:
			// A concurrent writer won after staging. Report an existing file.
		default:
			return nil, status
		}
	}
	return result, http.StatusOK
}
