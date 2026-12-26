package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strings"
)

// Keep the canonical byte representation used by both clients. In a sorted
// note, areaId precedes body, and x/y follow the content. The same slice is
// present (with escaped quotes) in records containing attachment references.
// The boundary is a compression hint, never a trust decision. The shard
// writer compares the bytes and authenticates the reconstructed full record.
// A future serializer or an unfamiliar shape can always use a whole record.
func noteLayoutBody(raw []byte) (start, end int) {
	body, last := []byte(`"body":`), []byte(`,"x":`)
	switch {
	case bytes.HasPrefix(raw, []byte(`{"value":{`)):
	case bytes.HasPrefix(raw, []byte(`{"text":["{`)):
		body, last = []byte(`\"body\":`), []byte(`,\"x\":`)
	default:
		return 0, 0
	}
	start = bytes.Index(raw, body)
	end = bytes.LastIndex(raw, last)
	if start <= 0 || end-start < 128 || !json.Valid(raw) {
		return 0, 0
	}
	return start, end
}

// A layout PUT uses the usual batch framing and authorization. The preamble
// cannot be a valid path length, so even a legacy server that loses the
// capability header cannot install a partial record under a full record ID.
const layoutPrefix = "VL1\x00"

func plainObject(t target, raw []byte) bool {
	h := sha256.New()
	io.WriteString(h, t.lineage+"/objects/")
	h.Write(raw)
	return t.name == "objects-"+hex.EncodeToString(h.Sum(nil))+".json"
}

// Each patch is [64 byte base id][u32 prefix length][prefix][suffix].
// Both objects must belong to this same cleartext project. Do not write
// anything unless the entire expanded, bounded batch has verified.
func (s *store) expandLayouts(r *http.Request, records []batchRecord) int {
	s.mu.RLock()
	protected := s.protectionSalt != nil
	s.mu.RUnlock()
	if protected {
		return http.StatusRequestEntityTooLarge
	}
	sources := make([]batchRecord, len(records))
	for i, rec := range records {
		if !strings.HasPrefix(rec.name, "objects-") || len(rec.data) < 68 || !hexID.Match(rec.data[:64]) {
			return http.StatusBadRequest
		}
		path := ".videron-sync/" + rec.lineage + "/objects/" + string(rec.data[:64]) + ".json"
		src, ok := recordTarget(path)
		if !ok || src.path == rec.path {
			return http.StatusBadRequest
		}
		sources[i] = batchRecord{target: src}
		if err := s.restoreDigest(src.path); err != nil {
			if errors.Is(err, errProjectGone) {
				return http.StatusGone
			}
			return http.StatusInternalServerError
		}
	}
	bases, status := s.downloadBatch(r, sources)
	if status != http.StatusOK {
		return status
	}
	budget := maxBatchBytes
	for i, rec := range records {
		base, ok := takeBatchField(&bases)
		if !ok || !plainObject(sources[i].target, base) {
			return http.StatusPreconditionFailed
		}
		lo, hi := noteLayoutBody(base)
		if hi == 0 {
			return http.StatusRequestEntityTooLarge
		}
		n := binary.BigEndian.Uint32(rec.data[64:68])
		parts := rec.data[68:]
		if uint64(n) > uint64(len(parts)) {
			return http.StatusBadRequest
		}
		size := len(parts) + (hi - lo)
		budget -= size + 8 + len(rec.path)
		if budget < 0 {
			return http.StatusRequestEntityTooLarge
		}
		out := make([]byte, 0, size)
		out = append(out, parts[:n]...)
		out = append(out, base[lo:hi]...)
		out = append(out, parts[n:]...)
		a, b := noteLayoutBody(out)
		if a != int(n) || b-a != hi-lo || !plainObject(rec.target, out) {
			return http.StatusBadRequest
		}
		records[i].data = out
	}
	return http.StatusOK
}
