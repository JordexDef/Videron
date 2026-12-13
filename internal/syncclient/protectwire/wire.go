// Package protectwire defines the one-shot, client-encrypted project replacement.
// The server receives ciphertext and a compare-and-swap digest, never the key.
package protectwire

import (
	"bytes"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"io"
	"maps"
	"slices"

	"videron/internal/vault"
)

const (
	Version          = "2"
	MaxRecords       = 1 << 20
	MaxBytes   int64 = 64 << 30
)

// Both headers use encoding/binary, big-endian. Exactly Count records follow
// Header, starting with main. Each Record is followed by Size ciphertext bytes.
type Header struct {
	Previous [32]byte
	Lineage  [64]byte
	Count    uint32
}

type Record struct {
	Kind   byte // m (main), o (object), r (revision)
	ID     [64]byte
	Size   int64
	Digest [32]byte
}

// Snapshot includes unattached objects, which do not advance the event cursor.
// Names and canonical paths cannot contain NUL.
func Snapshot(lineage, main, name string, files map[string]string) [32]byte {
	h := sha256.New()
	io.WriteString(h, "videron.protect.v1\x00"+lineage+"\x00"+main+"\x00"+name+"\x00")
	for _, path := range slices.Sorted(maps.Keys(files)) {
		io.WriteString(h, path+"\x00"+files[path]+"\x00")
	}
	var sum [32]byte
	h.Sum(sum[:0])
	return sum
}

// EnvelopeSalt validates Key.Seal's canonical JSON without allocating memory
// proportional to attachment size. Only the client can authenticate the GCM tag
// and check the correspondence between a record's ID and its plaintext.
func EnvelopeSalt(src io.Reader, size int64, main bool) ([]byte, error) {
	const delimiter = `,"data":"`
	var prefix [512]byte
	if size <= 0 {
		return nil, vault.ErrCorrupt
	}
	head := prefix[:min(size, int64(len(prefix)))]
	if _, err := io.ReadFull(src, head); err != nil {
		return nil, err
	}
	pos := bytes.Index(head, []byte(delimiter))
	if pos < 0 {
		return nil, vault.ErrCorrupt
	}
	pos += len(delimiter)
	scope := "videron.space.sync"
	if main {
		scope = "videron.space"
	}
	// Validate the exact same algorithm profile and salt as the local vault.
	dummy := append(bytes.Clone(head[:pos]), base64.StdEncoding.EncodeToString(make([]byte, 28))+`"}`...)
	env, err := vault.ParseEnvelope(dummy, scope)
	if err != nil {
		return nil, err
	}
	canonical, err := json.Marshal(env)
	if err != nil || !bytes.Equal(dummy, canonical) {
		return nil, vault.ErrCorrupt
	}
	data := io.MultiReader(bytes.NewReader(head[pos:]), src)
	remaining := size - int64(pos) - 2
	if remaining < 40 || remaining%4 != 0 {
		return nil, vault.ErrCorrupt
	}
	var block [8192]byte
	decoded := make([]byte, base64.StdEncoding.DecodedLen(len(block)))
	for remaining > 0 {
		chunk := block[:min(remaining, int64(len(block)))]
		if _, err := io.ReadFull(data, chunk); err != nil {
			return nil, err
		}
		remaining -= int64(len(chunk))
		n, err := base64.StdEncoding.Strict().Decode(decoded, chunk)
		if err != nil || bytes.IndexAny(chunk, "\r\n") >= 0 || remaining > 0 && n != len(decoded) {
			return nil, vault.ErrCorrupt
		}
	}
	if _, err := io.ReadFull(data, block[:2]); err != nil || string(block[:2]) != `"}` {
		return nil, vault.ErrCorrupt
	}
	return env.Salt, nil
}
