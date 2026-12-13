// Package backupvault seals a server snapshot for offline recovery using the
// workspace password. The server needs only the public key for that workspace.
package backupvault

import (
	"bytes"
	"crypto/aes"
	"crypto/cipher"
	"crypto/hpke"
	"crypto/mlkem"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"io"
	"math"
	"regexp"

	"videron/internal/vault"
)

// Version 1 binds the workspace Argon2id salt and the original lineage to
// the HPKE wrap. The header has fixed bounds before any password processing.
const (
	magic      = "VDBACK\x00\x01"
	saltEnd    = len(magic) + 16
	infoEnd    = saltEnd + 64
	keySize    = 32
	headerSize = infoEnd + mlkem.CiphertextSize768 + 32 + keySize + 16
	chunkSize  = 256 << 10
)

var lineage = regexp.MustCompile(`^[a-f0-9]{64}$`)

func recipient(k *vault.Key) (hpke.PrivateKey, error) {
	seed := k.RecordMAC("videron.backup.v1\x00MLKEM768-X25519\x00", nil)
	if seed == nil {
		return nil, vault.ErrLocked
	}
	defer clear(seed)
	return hpke.MLKEM768X25519().NewPrivateKey(seed)
}

// Public derives the recovery recipient from the unlocked workspace key.
func Public(k *vault.Key) ([]byte, error) {
	sk, err := recipient(k)
	if err != nil {
		return nil, err
	}
	return sk.PublicKey().Bytes(), nil
}

// Validate exercises encapsulation too, as parsing alone accepts low-order
// X25519 public keys that cannot receive an encrypted archive.
func Validate(public []byte) error {
	pk, err := hpke.MLKEM768X25519().NewPublicKey(public)
	if err != nil {
		return err
	}
	_, _, err = hpke.NewSender(pk, hpke.HKDFSHA256(), hpke.AES256GCM(), nil)
	return err
}

func readHeader(src io.Reader) ([]byte, error) {
	h := make([]byte, headerSize)
	if _, err := io.ReadFull(src, h); err != nil {
		return nil, err
	}
	if string(h[:len(magic)]) != magic || !lineage.Match(h[saltEnd:infoEnd]) {
		return nil, vault.ErrCorrupt
	}
	return h, nil
}

// Inspect consumes a fixed-size header. Only Open authenticates these fields.
func Inspect(src io.Reader) (salt []byte, context string, err error) {
	h, err := readHeader(src)
	if err != nil {
		return nil, "", err
	}
	return bytes.Clone(h[len(magic):saltEnd]), string(h[saltEnd:infoEnd]), nil
}

// Seal writes a new archive and returns a check for the persisted bytes.
// Call verify on a fresh reader before retiring the original. Defer forget
// immediately after a successful Seal to discard the one-time verification key.
func Seal(w io.Writer, src io.Reader, public, salt []byte, context string) (verify func(io.Reader) error, forget func(), err error) {
	if len(salt) != 16 || !lineage.MatchString(context) {
		return nil, nil, vault.ErrInvalid
	}
	pk, err := hpke.MLKEM768X25519().NewPublicKey(public)
	if err != nil {
		return nil, nil, err
	}
	key := make([]byte, keySize)
	defer func() {
		if err != nil {
			clear(key)
		}
	}()
	if _, err = rand.Read(key); err != nil {
		return nil, nil, err
	}
	h := append(append([]byte(magic), salt...), context...)
	wrapped, err := hpke.Seal(pk, hpke.HKDFSHA256(), hpke.AES256GCM(), h, key)
	if err != nil {
		return nil, nil, err
	}
	h = append(h, wrapped...)
	if len(h) != headerSize {
		return nil, nil, vault.ErrVersion
	}
	if err = write(w, h); err != nil {
		return nil, nil, err
	}
	sum := sha256.New()
	if err = encrypt(w, io.TeeReader(src, sum), h, key); err != nil {
		return nil, nil, err
	}
	expected := sum.Sum(nil)
	verify = func(r io.Reader) error {
		if key == nil {
			return vault.ErrLocked
		}
		actual, err := readHeader(r)
		if err != nil {
			return err
		}
		if !bytes.Equal(h, actual) {
			return vault.ErrCorrupt
		}
		digest := sha256.New()
		if err = decrypt(digest, r, actual, key); err != nil {
			return err
		}
		if !bytes.Equal(digest.Sum(nil), expected) {
			return vault.ErrCorrupt
		}
		return nil
	}
	return verify, func() { clear(key); key = nil }, nil
}

// Open streams authenticated chunks. Stage the destination privately and
// publish it only on success, after the final empty chunk and EOF are checked.
func Open(dst io.Writer, src io.Reader, password, context string) error {
	h, err := readHeader(src)
	if err != nil {
		return err
	}
	if string(h[saltEnd:infoEnd]) != context {
		return vault.ErrCorrupt
	}
	k := vault.DeriveKey(password, h[len(magic):saltEnd])
	sk, err := recipient(k)
	k.Forget()
	if err != nil {
		return err
	}
	return openWithHeader(dst, src, sk, h)
}

// OpenWithKey restores an archive with a key already unlocked locally. The
// caller owns the key and must supply the original pre-protection lineage.
func OpenWithKey(dst io.Writer, src io.Reader, k *vault.Key, context string) error {
	h, err := readHeader(src)
	if err != nil {
		return err
	}
	if k == nil || !k.MatchesSalt(h[len(magic):saltEnd]) || string(h[saltEnd:infoEnd]) != context {
		return vault.ErrCorrupt
	}
	sk, err := recipient(k)
	if err != nil {
		return err
	}
	return openWithHeader(dst, src, sk, h)
}

func openWithHeader(dst io.Writer, src io.Reader, sk hpke.PrivateKey, h []byte) error {
	key, err := hpke.Open(sk, hpke.HKDFSHA256(), hpke.AES256GCM(), h[:infoEnd], h[infoEnd:])
	if err != nil {
		return vault.ErrPassword
	}
	defer clear(key)
	return decrypt(dst, src, h, key)
}

func gcm(key []byte) (cipher.AEAD, error) {
	block, err := aes.NewCipher(key)
	if err != nil {
		return nil, err
	}
	return cipher.NewGCMWithRandomNonce(block)
}

func write(dst io.Writer, p []byte) error {
	n, err := dst.Write(p)
	if err == nil && n != len(p) {
		return io.ErrShortWrite
	}
	return err
}

// Each frame carries a big-endian plaintext length, random nonce, ciphertext
// and tag. Its authenticated data binds the entire header, position and length.
// The last frame has length zero even when the archive is empty.
func encrypt(w io.Writer, src io.Reader, header, key []byte) error {
	aead, err := gcm(key)
	if err != nil {
		return err
	}
	aad := frameMetadata(header)
	buf := make([]byte, chunkSize+aead.Overhead())
	defer clear(buf)
	done := false
	for i := uint32(0); ; i++ {
		n := 0
		if !done {
			n, err = readChunk(src, buf[:chunkSize])
			if err != nil && err != io.EOF {
				return err
			}
			done = err == io.EOF
		}
		if i == math.MaxUint32 && n != 0 {
			return vault.ErrInvalid
		}
		binary.BigEndian.PutUint32(aad[sha256.Size:], i)
		length := aad[sha256.Size+4:]
		binary.BigEndian.PutUint32(length, uint32(n))
		if err = write(w, length); err != nil {
			return err
		}
		sealed := aead.Seal(buf[:0], nil, buf[:n], aad[:])
		if err = write(w, sealed); err != nil || n == 0 {
			return err
		}
	}
}

func frameMetadata(header []byte) (aad [sha256.Size + 8]byte) {
	digest := sha256.Sum256(header)
	copy(aad[:], digest[:])
	return aad
}

// A source that reports io.ErrUnexpectedEOF must never produce a complete
// archive. io.ReadFull cannot distinguish that error from a normal short tail.
func readChunk(r io.Reader, p []byte) (int, error) {
	n := 0
	for idle := 0; n < len(p); {
		got, err := r.Read(p[n:])
		n += got
		if err != nil {
			return n, err
		}
		if got > 0 {
			idle = 0
			continue
		}
		idle++
		if idle >= 100 {
			return 0, io.ErrNoProgress
		}
	}
	return n, nil
}

func decrypt(dst io.Writer, src io.Reader, header, key []byte) error {
	aead, err := gcm(key)
	if err != nil {
		return err
	}
	aad := frameMetadata(header)
	buf := make([]byte, chunkSize+aead.Overhead())
	defer clear(buf)
	for i := uint32(0); ; i++ {
		binary.BigEndian.PutUint32(aad[sha256.Size:], i)
		length := aad[sha256.Size+4:]
		if _, err = io.ReadFull(src, length); err != nil {
			return err
		}
		n := binary.BigEndian.Uint32(length)
		if n > chunkSize || i == math.MaxUint32 && n != 0 {
			return vault.ErrCorrupt
		}
		sealed := buf[:int(n)+aead.Overhead()]
		if _, err = io.ReadFull(src, sealed); err != nil {
			return err
		}
		data, err := aead.Open(buf[:0], nil, sealed, aad[:])
		if err != nil {
			return vault.ErrCorrupt
		}
		if n == 0 {
			if _, err := io.ReadFull(src, buf[:1]); err != io.EOF {
				return vault.ErrCorrupt
			}
			return nil
		}
		if err := write(dst, data); err != nil {
			return err
		}
	}
}
