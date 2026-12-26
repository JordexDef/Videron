package syncserver

import (
	"bytes"
	"compress/flate"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"io"
	"io/fs"
	"os"
	"strings"
)

// Each shard is immutable and bound to its project. Records are individually
// seekable so a single GET never inflates the entire shard. A repeated note
// body may refer to a range of an earlier standalone object in the same shard.
// The on-disk format stores byte offsets, independent of future JSON codecs.
const (
	packMagic        = "VDRPK01\x00"
	maxPackedRecord  = 1 << 20
	maxShardBytes    = 4 << 20
	maxShardRecords  = 256
	maxShardDisk     = maxShardBytes + maxShardRecords*128 + 128
	packRecordHeader = 1 + 32 + 32 + 4 + 4
	packRangeHeader  = 32 + 4 + 4 + 4
)

var errPack = errors.New("invalid or incomplete project pack")

type packRange struct {
	base                  *packedRecord
	start, length, insert int
}
type packedRecord struct {
	shard, digest string
	offset        int64
	size, stored  int
	shared        *packRange
	body          string
}

func packDigest(data []byte) string {
	sum := sha256.Sum256(data)
	return hex.EncodeToString(sum[:])
}

func packName(digest string) string { return ".videron-" + digest + ".pack" }

func sharedBody(data []byte) (string, int, int) {
	start, end := noteLayoutBody(data)
	if start < 0 || end > len(data) || end-start <= packRangeHeader {
		return "", 0, 0
	}
	return packDigest(data[start:end]), start, end
}

func (rec *packedRecord) read(src io.ReaderAt) ([]byte, error) {
	size := rec.size
	if rec.shared != nil {
		size -= rec.shared.length
	}
	if rec.size < 1 || rec.size > maxPackedRecord || rec.stored < 0 || rec.stored > size {
		return nil, errPack
	}
	encoded := make([]byte, rec.stored)
	if _, err := src.ReadAt(encoded, rec.offset); err != nil {
		return nil, err
	}
	data := encoded
	if rec.stored < size {
		source := bytes.NewReader(encoded)
		r := flate.NewReader(source)
		var err error
		data, err = io.ReadAll(io.LimitReader(r, int64(size)+1))
		if closeErr := r.Close(); err != nil || closeErr != nil || source.Len() != 0 || len(data) != size {
			return nil, errPack
		}
	}
	if ref := rec.shared; ref != nil {
		if ref.base == nil || ref.base.shared != nil || ref.start < 0 || ref.length <= 0 || ref.start > ref.base.size-ref.length || ref.insert < 0 || ref.insert > len(data) {
			return nil, errPack
		}
		base, err := ref.base.read(src)
		if err != nil {
			return nil, err
		}
		out := make([]byte, 0, rec.size)
		out = append(out, data[:ref.insert]...)
		out = append(out, base[ref.start:ref.start+ref.length]...)
		data = append(out, data[ref.insert:]...)
	}
	if len(data) != rec.size || packDigest(data) != rec.digest {
		return nil, errPack
	}
	return data, nil
}

// Verify the whole shard and every reconstructed record before indexing it.
// Bounds apply before decompression to both the container and each record.
func decodeShard(raw []byte, lineage, digest string) (map[string]*packedRecord, error) {
	header := packMagic + lineage
	if len(raw) > maxShardDisk || len(raw) <= len(header) || !bytes.HasPrefix(raw, []byte(header)) || packDigest(raw) != digest {
		return nil, errPack
	}
	records := make(map[string]*packedRecord)
	r := bytes.NewReader(raw)
	total := 0
	for pos := len(header); pos < len(raw); {
		if len(raw)-pos < packRecordHeader || len(records) >= maxShardRecords {
			return nil, errPack
		}
		h := raw[pos : pos+packRecordHeader]
		pos += packRecordHeader
		kind := "objects"
		if h[0] == 'r' {
			kind = "revisions"
		} else if h[0] != 'o' && h[0] != 's' {
			return nil, errPack
		}
		name := kind + "-" + hex.EncodeToString(h[1:33]) + ".json"
		if records[name] != nil {
			return nil, errPack
		}
		rec := &packedRecord{shard: digest, digest: hex.EncodeToString(h[33:65]), size: int(binary.BigEndian.Uint32(h[65:])), stored: int(binary.BigEndian.Uint32(h[69:]))}
		if rec.size < 1 || rec.size > maxPackedRecord || rec.stored < 0 || rec.stored > rec.size || total > maxShardBytes-rec.size {
			return nil, errPack
		}
		total += rec.size
		if h[0] == 's' {
			if len(raw)-pos < packRangeHeader {
				return nil, errPack
			}
			q := raw[pos : pos+packRangeHeader]
			pos += packRangeHeader
			rec.shared = &packRange{base: records["objects-"+hex.EncodeToString(q[:32])+".json"], start: int(binary.BigEndian.Uint32(q[32:])), length: int(binary.BigEndian.Uint32(q[36:])), insert: int(binary.BigEndian.Uint32(q[40:]))}
			if rec.shared.length <= 0 || rec.shared.length > rec.size {
				return nil, errPack
			}
		}
		if len(raw)-pos < rec.stored {
			return nil, errPack
		}
		rec.offset = int64(pos)
		data, err := rec.read(r)
		if err != nil {
			return nil, err
		}
		if kind == "objects" {
			rec.body, _, _ = sharedBody(data)
		}
		records[name] = rec
		pos += rec.stored
	}
	return records, nil
}

type packInput struct {
	name string
	data []byte
}
type bodyRange struct {
	id    []byte
	start int
	data  []byte
}

func encodeShard(lineage string, records []packInput) ([]byte, error) {
	if !hexID.MatchString(lineage) || len(records) == 0 || len(records) > maxShardRecords {
		return nil, errPack
	}
	raw := []byte(packMagic + lineage)
	var compressed bytes.Buffer
	z, err := flate.NewWriter(&compressed, flate.BestSpeed)
	if err != nil {
		return nil, err
	}
	bodies := map[string]bodyRange{}
	total := 0
	for _, item := range records {
		m := diskBlob.FindStringSubmatch(item.name)
		if m == nil || len(item.data) < 1 || len(item.data) > maxPackedRecord || total > maxShardBytes-len(item.data) {
			return nil, errPack
		}
		total += len(item.data)
		id, _ := hex.DecodeString(m[2])
		sum := sha256.Sum256(item.data)
		kind := m[1][0]
		data := item.data
		var shared []byte
		if kind == 'o' {
			if body, start, end := sharedBody(data); body != "" {
				if basis, ok := bodies[body]; ok && bytes.Equal(basis.data, data[start:end]) {
					kind = 's'
					shared = append(shared, basis.id...)
					for _, n := range []int{basis.start, end - start, start} {
						shared = binary.BigEndian.AppendUint32(shared, uint32(n))
					}
					data = append(bytes.Clone(data[:start]), data[end:]...)
				} else {
					bodies[body] = bodyRange{id, start, data[start:end]}
				}
			}
		}
		if len(data) >= 96 {
			compressed.Reset()
			z.Reset(&compressed)
			if _, err := z.Write(data); err != nil {
				return nil, err
			}
			if err := z.Close(); err != nil {
				return nil, err
			}
			if compressed.Len() < len(data) {
				data = compressed.Bytes()
			}
		}
		raw = append(raw, kind)
		raw = append(raw, id...)
		raw = append(raw, sum[:]...)
		raw = binary.BigEndian.AppendUint32(raw, uint32(len(item.data)))
		raw = binary.BigEndian.AppendUint32(raw, uint32(len(data)))
		raw = append(raw, shared...)
		raw = append(raw, data...)
	}
	return raw, nil
}

type logicalFile interface {
	io.ReadSeekCloser
	Stat() (fs.FileInfo, error)
}

type recordInfo struct {
	fs.FileInfo
	size int64
}

func (i recordInfo) Size() int64 { return i.size }

type memoryRecord struct {
	*bytes.Reader
	info recordInfo
}

func (f memoryRecord) Close() error               { return nil }
func (f memoryRecord) Stat() (fs.FileInfo, error) { return f.info, nil }

func openLogical(root *os.Root, packed map[string]*packedRecord, name string) (logicalFile, error) {
	rec := packed[name]
	if rec == nil {
		return regularFile(root, name)
	}
	f, err := regularFile(root, packName(rec.shard))
	if err != nil {
		return nil, err
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return nil, err
	}
	data, err := rec.read(f)
	if err != nil {
		return nil, err
	}
	return memoryRecord{bytes.NewReader(data), recordInfo{info, int64(rec.size)}}, nil
}

func (s *store) recordHash(name string) (string, error) {
	if s.packed[name] == nil {
		return fileHash(s.root, name)
	}
	f, err := openLogical(s.root, s.packed, name)
	if err != nil {
		return "", err
	}
	defer f.Close()
	// openLogical verified the digest of the reconstructed bytes.
	return s.packed[name].digest, nil
}

func logicalPath(lineage, name string) string {
	kind, id, _ := strings.Cut(strings.TrimSuffix(name, ".json"), "-")
	return ".videron-sync/" + lineage + "/" + kind + "/" + id + ".json"
}
