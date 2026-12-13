package backupvault

import (
	"bytes"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"os"
	"strings"
	"testing"
	"testing/iotest"

	"videron/internal/vault"
)

const (
	password  = "backup restore fixture"
	contextID = "9ac6a0ad04b5787d2c66bffe67d48492975c0728ff04fbdc0bd8551357e8a365"
)

var salt = []byte("0123456789abcdef")

func testRecipient(t *testing.T) []byte {
	t.Helper()
	k := vault.DeriveKey(password, salt)
	public, err := Public(k)
	k.Forget()
	if err != nil || len(public) != 1216 || Validate(public) != nil {
		t.Fatal("invalid recovery recipient", err)
	}
	if _, err := Public(k); !errors.Is(err, vault.ErrLocked) {
		t.Fatal("derived a key from a locked workspace", err)
	}
	return public
}

func TestSealAndRestore(t *testing.T) {
	public := testRecipient(t)
	for _, size := range []int{0, 1, chunkSize, 2*chunkSize + 11} {
		t.Run(fmt.Sprint(size), func(t *testing.T) {
			original := bytes.Repeat([]byte("private history"), size/15+1)[:size]
			var data, restored bytes.Buffer
			verify, forget, err := Seal(&data, iotest.DataErrReader(bytes.NewReader(original)), public, salt, contextID)
			if err != nil {
				t.Fatal(err)
			}
			defer forget()
			if size >= chunkSize && bytes.Contains(data.Bytes(), []byte("private history")) {
				t.Fatal("found plaintext")
			}
			if err = verify(bytes.NewReader(data.Bytes())); err != nil {
				t.Fatal(err)
			}
			forget()
			if err = verify(bytes.NewReader(data.Bytes())); !errors.Is(err, vault.ErrLocked) {
				t.Fatal("verification key retained", err)
			}
			r := bytes.NewReader(data.Bytes())
			s, ctx, err := Inspect(r)
			if err != nil || !bytes.Equal(s, salt) || ctx != contextID || data.Len()-r.Len() != headerSize {
				t.Fatal("invalid header", err)
			}
			if err = Open(&restored, bytes.NewReader(data.Bytes()), password, ctx); err != nil || !bytes.Equal(original, restored.Bytes()) {
				t.Fatal("restore", err)
			}
		})
	}
}

func TestOpenWithUnlockedKey(t *testing.T) {
	key := vault.DeriveKey(password, salt)
	defer key.Forget()
	wrong := vault.DeriveKey("another password", salt)
	defer wrong.Forget()
	other := vault.DeriveKey(password, bytes.Repeat([]byte{9}, len(salt)))
	defer other.Forget()
	var archive bytes.Buffer
	_, forget, err := Seal(&archive, strings.NewReader("snapshot"), testRecipient(t), salt, contextID)
	if err != nil {
		t.Fatal(err)
	}
	defer forget()
	open := func(k *vault.Key, lineage string, want error) {
		t.Helper()
		var out bytes.Buffer
		err := OpenWithKey(&out, bytes.NewReader(archive.Bytes()), k, lineage)
		if !errors.Is(err, want) || want != nil && out.Len() != 0 || want == nil && out.String() != "snapshot" {
			t.Fatal("unexpected recovery", err, out.Len())
		}
	}
	open(nil, contextID, vault.ErrCorrupt)
	open(wrong, contextID, vault.ErrPassword)
	open(other, contextID, vault.ErrCorrupt)
	open(key, strings.Repeat("b", 64), vault.ErrCorrupt)
	open(key, contextID, nil)
	open(key, contextID, nil) // A restore must not consume the session's key.
	key.Forget()
	open(key, contextID, vault.ErrLocked)
}

func TestArchiveIntegrity(t *testing.T) {
	public := testRecipient(t)
	payload := bytes.Repeat([]byte("xy"), chunkSize)
	var a, b bytes.Buffer
	verify, forget, err := Seal(&a, bytes.NewReader(payload), public, salt, contextID)
	if err != nil {
		t.Fatal(err)
	}
	defer forget()
	_, forgetB, err := Seal(&b, bytes.NewReader(payload), public, salt, contextID)
	if err != nil {
		t.Fatal(err)
	}
	defer forgetB()
	raw := a.Bytes()
	if bytes.Equal(raw, b.Bytes()) || verify(&b) == nil {
		t.Fatal("archives interchangeable")
	}
	var out bytes.Buffer
	if err = Open(&out, bytes.NewReader(raw), "wrong workspace password", contextID); !errors.Is(err, vault.ErrPassword) || out.Len() != 0 {
		t.Fatal("incorrect password", err)
	}
	if err = Open(&out, bytes.NewReader(raw), password, strings.Repeat("a", 64)); err == nil || out.Len() != 0 {
		t.Fatal("incorrect context")
	}
	// Each full frame has a four-byte length, a nonce and an authentication tag.
	const frame = 4 + 12 + chunkSize + 16
	for _, offset := range []int{0, len(magic), saltEnd, infoEnd, headerSize - 1, headerSize, headerSize + 4, headerSize + 39, headerSize + frame - 1, len(raw) - 1} {
		altered := bytes.Clone(raw)
		altered[offset] ^= 1
		if verify(bytes.NewReader(altered)) == nil || Open(io.Discard, bytes.NewReader(altered), password, contextID) == nil {
			t.Fatal("accepted altered byte", offset)
		}
	}
	for _, offset := range []int{0, headerSize - 1, headerSize, headerSize + frame, len(raw) - 32, len(raw) - 1} {
		if verify(bytes.NewReader(raw[:offset])) == nil {
			t.Fatal("accepted truncation", offset)
		}
	}
	if verify(bytes.NewReader(append(bytes.Clone(raw), 0))) == nil {
		t.Fatal("accepted trailing byte")
	}
	first, second := raw[headerSize:headerSize+frame], raw[headerSize+frame:headerSize+2*frame]
	for _, pair := range [][]byte{bytes.Join([][]byte{second, first}, nil), bytes.Repeat(first, 2)} {
		altered := bytes.Clone(raw)
		copy(altered[headerSize:], pair)
		if verify(bytes.NewReader(altered)) == nil {
			t.Fatal("accepted reordered or repeated frames")
		}
	}
}

type shortWriter struct{}

func (shortWriter) Write(p []byte) (int, error) { return len(p) - 1, nil }

func TestRejectInvalidInput(t *testing.T) {
	public := testRecipient(t)
	lowOrder := bytes.Clone(public)
	clear(lowOrder[len(lowOrder)-32:])
	for _, bad := range [][]byte{nil, public[1:], lowOrder, bytes.Repeat([]byte{0xff}, len(public))} {
		if Validate(bad) == nil {
			t.Fatal("invalid public key")
		}
		if _, _, err := Seal(io.Discard, strings.NewReader(""), bad, salt, contextID); err == nil {
			t.Fatal("sealed for invalid recipient")
		}
	}
	for _, context := range []string{"", strings.Repeat("Z", 64), contextID + "0"} {
		if _, _, err := Seal(io.Discard, strings.NewReader(""), public, salt, context); err == nil {
			t.Fatal("invalid context")
		}
	}
	if _, _, err := Seal(io.Discard, strings.NewReader(""), public, salt[:15], contextID); err == nil {
		t.Fatal("invalid salt")
	}
	if _, _, err := Seal(shortWriter{}, strings.NewReader("test"), public, salt, contextID); !errors.Is(err, io.ErrShortWrite) {
		t.Fatal(err)
	}
	truncated := io.MultiReader(strings.NewReader("test"), iotest.ErrReader(io.ErrUnexpectedEOF))
	if _, _, err := Seal(io.Discard, truncated, public, salt, contextID); !errors.Is(err, io.ErrUnexpectedEOF) {
		t.Fatal("sealed partial input", err)
	}
}

// A frozen artifact catches incompatible changes to the KEM, recipient
// derivation, or framing even when Seal and Open still round-trip together.
func TestRecoveryFixture(t *testing.T) {
	raw, err := os.ReadFile("testdata/v1.b64")
	if err != nil {
		t.Fatal(err)
	}
	src := base64.NewDecoder(base64.StdEncoding, bytes.NewReader(raw))
	var out bytes.Buffer
	if err := Open(&out, src, password, contextID); err != nil || out.String() != "historical record" {
		t.Fatal("cannot read v1 backup", err)
	}
}
