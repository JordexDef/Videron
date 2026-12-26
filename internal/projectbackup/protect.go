package projectbackup

import (
	"archive/tar"
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"io"
	"os"

	"videron/internal/backupvault"
)

// Plan holds a verified, unpublished ciphertext or a recoverable retirement.
// Callers serialize operations on each offline project directory.
type Plan struct {
	root                *os.Root
	lineage             string
	recipient, digest   [32]byte
	prepared, committed bool
}

func (p *Plan) ArchiveDigest() string { return hex.EncodeToString(p.digest[:]) }

// Close aborts preparation. Once the receipt has been published, even the
// staged archive belongs to crash recovery and must never be discarded.
func (p *Plan) Close() {
	if p == nil || p.root == nil {
		return
	}
	if p.prepared {
		_ = removeStage(p.root)
	}
	p.root.Close()
	p.root = nil
}

func Prepare(dir, lineage string, public, salt []byte) (*Plan, error) {
	if !lineageID.MatchString(lineage) || len(salt) != 16 {
		return nil, badBackup
	}
	root, err := directory(dir)
	if err != nil {
		return nil, err
	}
	h := sha256.New()
	h.Write(public)
	h.Write(salt)
	p := &Plan{root: root, lineage: lineage}
	h.Sum(p.recipient[:0])
	if err := p.prepare(public, salt); err != nil {
		p.Close()
		return nil, err
	}
	return p, nil
}

func (p *Plan) prepare(public, salt []byte) error {
	e, err := scan(p.root, p.lineage)
	if err != nil {
		return err
	}
	if e.receipt {
		// Retirement can lose main before a crash. Never regenerate an
		// archive from this potentially incomplete set of remaining files.
		if e.stageReceipt || e.archive == e.stage {
			return badBackup
		}
		_, err = p.readReceipt(Receipt)
		return err
	}
	if e.archive || e.lineage == "" {
		return badBackup
	}
	if err = removeStage(p.root); err != nil {
		return err
	}
	p.prepared = true
	var records []byte
	var verify func(io.Reader) error
	var forget func()
	err = create(p.root, staged, func(w io.Writer) error {
		src, dst := io.Pipe()
		done := make(chan error, 1)
		go func() {
			var packing error
			records, packing = p.pack(dst, e.files)
			dst.CloseWithError(packing)
			done <- packing
		}()
		var sealErr error
		verify, forget, sealErr = backupvault.Seal(w, src, public, salt, p.lineage)
		src.CloseWithError(sealErr)
		if packErr := <-done; packErr != nil {
			return packErr
		}
		return sealErr
	})
	if forget != nil {
		defer forget()
	}
	if err != nil {
		return err
	}
	f, err := regular(p.root, staged)
	if err != nil {
		return err
	}
	defer f.Close()
	h := sha256.New()
	if err = verify(io.TeeReader(f, h)); err != nil {
		return err
	}
	h.Sum(p.digest[:0])
	// A temporary journal binds the exact on-disk ciphertext to the
	// recipient and original records. Store only digests, no note contents.
	body := append([]byte(p.lineage), p.recipient[:]...)
	body = append(body, p.digest[:]...)
	body = append(body, records...)
	sum := sha256.Sum256(body)
	err = create(p.root, stagedReceipt, func(w io.Writer) error {
		_, err := w.Write(append(body, sum[:]...))
		return err
	})
	if err != nil {
		return err
	}
	return syncDir(p.root)
}

func (p *Plan) pack(dst io.Writer, files []string) ([]byte, error) {
	w := tar.NewWriter(dst)
	var size int64
	records := make([]byte, 0, len(files)*32)
	for _, name := range files {
		hash, err := copyRecord(p.root, name, p.lineage, w, func(n int64) error {
			size += n
			if size > maxTotal {
				return badBackup
			}
			return w.WriteHeader(&tar.Header{Format: tar.FormatUSTAR, Name: name, Mode: 0600, Typeflag: tar.TypeReg, Size: n})
		})
		if err != nil {
			return nil, err
		}
		records = append(records, hash[:]...)
	}
	return records, w.Close()
}

func (p *Plan) readReceipt(name string) (map[[32]byte]bool, error) {
	f, err := regular(p.root, name)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	const maxLen = 160 + 32*maxFiles
	raw, err := io.ReadAll(io.LimitReader(f, maxLen+1))
	if err != nil || len(raw) > maxLen || len(raw) < 192 || len(raw)%32 != 0 {
		return nil, badBackup
	}
	n := len(raw) - 32
	sum := sha256.Sum256(raw[:n])
	if !bytes.Equal(sum[:], raw[n:]) || string(raw[:64]) != p.lineage || !bytes.Equal(raw[64:96], p.recipient[:]) {
		return nil, badBackup
	}
	digest := [32]byte(raw[96:128])
	if p.digest != ([32]byte{}) && p.digest != digest {
		return nil, badBackup
	}
	p.digest = digest
	recorded := make(map[[32]byte]bool, (n-128)/32)
	for i := 128; i < n; i += 32 {
		recorded[[32]byte(raw[i:i+32])] = true
	}
	if len(recorded) != (n-128)/32 {
		return nil, badBackup
	}
	return recorded, nil
}

func checkArchive(root *os.Root, name string, digest [32]byte) error {
	f, err := regular(root, name)
	if err != nil {
		return err
	}
	defer f.Close()
	h := sha256.New()
	if _, err = io.Copy(h, f); err != nil {
		return err
	}
	if !bytes.Equal(h.Sum(nil), digest[:]) {
		return badBackup
	}
	return nil
}

// Commit publishes the journal first. A crash may leave either filename for
// the ciphertext. No original is retired until both are durable and checked.
func (p *Plan) Commit() error {
	if p.committed {
		return nil
	}
	if p.root == nil {
		return badBackup
	}
	e, err := scan(p.root, p.lineage)
	if err != nil {
		return err
	}
	journal := Receipt
	if p.prepared {
		if e.lineage == "" || e.receipt || !e.stageReceipt || !e.stage || e.archive {
			return badBackup
		}
		journal = stagedReceipt
	} else if !e.receipt || e.stageReceipt || e.archive == e.stage {
		return badBackup
	}
	recorded, err := p.readReceipt(journal)
	if err != nil {
		return err
	}
	if p.prepared && len(e.files) != len(recorded) {
		return badBackup
	}
	for _, name := range e.files {
		hash, err := copyRecord(p.root, name, p.lineage, nil, nil)
		if err != nil {
			return err
		}
		if !recorded[hash] {
			return badBackup
		}
	}
	if p.prepared {
		if err := checkArchive(p.root, staged, p.digest); err != nil {
			return err
		}
		p.prepared = false
		if err = publish(p.root, stagedReceipt, Receipt); err != nil {
			return err
		}
	}
	if e.stage {
		if err = publish(p.root, staged, Archive); err != nil {
			return err
		}
	}
	if err = checkArchive(p.root, Archive, p.digest); err != nil {
		return err
	}
	if err = syncDir(p.root); err != nil {
		return err
	}
	for _, name := range e.files {
		if err = p.root.Remove(name); err != nil {
			return err
		}
	}
	if err = syncDir(p.root); err != nil {
		return err
	}
	e, err = scan(p.root, p.lineage)
	if err != nil || !e.archive || !e.receipt || e.stage || e.stageReceipt || len(e.files) != 0 {
		return badBackup
	}
	if err = p.root.Remove(Receipt); err != nil {
		return err
	}
	if err = syncDir(p.root); err != nil {
		return err
	}
	p.committed = true
	return nil
}

// Committed verifies a completed backup against the server's pending
// transaction, distinguishing a clean retirement from an absent mount.
func Committed(dir, lineage, digest string, salt []byte) error {
	if !lineageID.MatchString(lineage) || !lineageID.MatchString(digest) {
		return badBackup
	}
	root, err := directory(dir)
	if err != nil {
		return err
	}
	defer root.Close()
	e, err := scan(root, lineage)
	if err != nil || !e.complete() {
		return badBackup
	}
	f, err := regular(root, Archive)
	if err != nil {
		return err
	}
	defer f.Close()
	actual, id, err := backupvault.Inspect(f)
	if err != nil || !bytes.Equal(actual, salt) || id != lineage {
		return badBackup
	}
	sum, _ := hex.DecodeString(digest)
	return checkArchive(root, Archive, [32]byte(sum))
}
