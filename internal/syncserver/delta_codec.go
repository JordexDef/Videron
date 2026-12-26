package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"net/http"
)

const (
	maxDeltaRevision = 4 << 20
	minDeltaTarget   = 4096
	maxDeltaBytes    = 256 << 10
	maxDeltaOps      = 256
	deltaHeader      = 2 * sha256.Size
)

// X-Videron-Delta: 1. Two raw SHA-256 digests (base, target) followed by
// COPY(0, offset, length) or ADD(1, length, bytes) until EOF. Unsigned 32-bit
// integers use network byte order. A copy always reads from the fixed base.
func applyRevisionDelta(base, patch []byte) ([]byte, int) {
	size := len(patch)
	if size > maxDeltaBytes || len(base) < minDeltaTarget || len(base) > maxDeltaRevision {
		return nil, http.StatusRequestEntityTooLarge
	}
	if size <= deltaHeader {
		return nil, http.StatusBadRequest
	}
	from := sha256.Sum256(base)
	if !bytes.Equal(from[:], patch[:sha256.Size]) {
		return nil, http.StatusPreconditionFailed
	}
	expected := patch[sha256.Size:deltaHeader]
	patch = patch[deltaHeader:]
	out := make([]byte, 0, len(base))
	for i := 0; len(patch) != 0; i++ {
		if i >= maxDeltaOps || len(patch) < 5 {
			return nil, http.StatusBadRequest
		}
		tag := patch[0]
		patch = patch[1:]
		var offset uint32
		if tag == 0 {
			if len(patch) < 8 {
				return nil, http.StatusBadRequest
			}
			offset = binary.BigEndian.Uint32(patch)
			patch = patch[4:]
		} else if tag != 1 {
			return nil, http.StatusBadRequest
		}
		n := binary.BigEndian.Uint32(patch)
		patch = patch[4:]
		if n == 0 {
			return nil, http.StatusBadRequest
		}
		if n > uint32(maxDeltaRevision-len(out)) {
			return nil, http.StatusRequestEntityTooLarge
		}
		if tag == 0 {
			if offset > uint32(len(base)) || n > uint32(len(base))-offset {
				return nil, http.StatusBadRequest
			}
			out = append(out, base[offset:offset+n]...)
		} else {
			if n > uint32(len(patch)) {
				return nil, http.StatusBadRequest
			}
			out = append(out, patch[:n]...)
			patch = patch[n:]
		}
	}
	if len(out) < minDeltaTarget || size*2 >= len(out) {
		return nil, http.StatusRequestEntityTooLarge
	}
	actual := sha256.Sum256(out)
	if !bytes.Equal(actual[:], expected) {
		return nil, http.StatusPreconditionFailed
	}
	return out, http.StatusOK
}

// Index fixed-size anchors in the base, then scan the target once. Prefer
// the previous alignment (most edits merely replace two 64-byte IDs). A
// shifted run after an insertion or deletion finds its next sampled anchor.
// Keep one candidate per anchor so repetitive input cannot cause a nested
// search. Return nil when transferring the entire revision is preferable.
func makeRevisionDelta(base, data []byte) []byte {
	const width = 64
	if len(base) < minDeltaTarget || len(base) > maxDeltaRevision || len(data) < minDeltaTarget || len(data) > maxDeltaRevision {
		return nil
	}
	from, to := sha256.Sum256(base), sha256.Sum256(data)
	patch := append(from[:], to[:]...)
	limit := min(maxDeltaBytes, (len(data)-1)/2)
	anchors := make(map[[width]byte]int, len(base)/128)
	for i := 0; i+width <= len(base); i += 128 {
		anchors[[width]byte(base[i:])] = i
	}
	ops := 0
	add := func(literal []byte) bool {
		if len(literal) == 0 {
			return true
		}
		if ops == maxDeltaOps || len(patch)+5+len(literal) > limit {
			return false
		}
		patch = binary.BigEndian.AppendUint32(append(patch, 1), uint32(len(literal)))
		patch = append(patch, literal...)
		ops++
		return true
	}
	start, shift := 0, 0
	for pos := 0; pos+width <= len(data); {
		if len(patch)+pos-start > limit {
			return nil
		}
		key := [width]byte(data[pos:])
		offset := pos + shift
		if offset+width > len(base) || [width]byte(base[offset:]) != key {
			var found bool
			offset, found = anchors[key]
			if !found {
				pos++
				continue
			}
		}
		if !add(data[start:pos]) || ops == maxDeltaOps || len(patch)+9 > limit {
			return nil
		}
		n := width
		end := min(len(data)-pos, len(base)-offset)
		for n < end && base[offset+n] == data[pos+n] {
			n++
		}
		patch = binary.BigEndian.AppendUint32(append(patch, 0), uint32(offset))
		patch = binary.BigEndian.AppendUint32(patch, uint32(n))
		ops++
		shift = offset - pos
		pos += n
		start = pos
	}
	if !add(data[start:]) {
		return nil
	}
	return patch
}
