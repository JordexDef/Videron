package projectbackup

import (
	"archive/tar"
	"bytes"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"videron/internal/backupvault"
	"videron/internal/vault"
)

const secret = "sample recovery password"
const lineage = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef"
const mainName = "main-" + lineage
const objectName = "objects-" + lineage + ".json"
const revisionName = "revisions-" + lineage + ".json"

func recoveryKey(t *testing.T) ([]byte, []byte) {
	t.Helper()
	salt := bytes.Repeat([]byte{22}, 16)
	k := vault.DeriveKey(secret, salt)
	defer k.Forget()
	public, err := backupvault.Public(k)
	if err != nil {
		t.Fatal(err)
	}
	return public, salt
}

func snapshot(t *testing.T, named bool) (string, map[string]string) {
	t.Helper()
	root := t.TempDir()
	data := map[string]string{
		mainName:     "old root record",
		revisionName: "deleted note title",
		objectName:   strings.Repeat("secret historical text", 30000),
	}
	if named {
		data["name"] = "private project name"
	}
	for name, raw := range data {
		if err := os.WriteFile(filepath.Join(root, name), []byte(raw), 0600); err != nil {
			t.Fatal(err)
		}
	}
	return root, data
}
func assertRestored(t *testing.T, dir string, data map[string]string) {
	t.Helper()
	files, err := os.ReadDir(dir)
	if err != nil || len(files) != len(data) {
		t.Fatal("incomplete directory", files, err)
	}
	for name, raw := range data {
		got, err := os.ReadFile(filepath.Join(dir, name))
		if err != nil || string(got) != raw {
			t.Fatal("lost file", name, err)
		}
	}
}

func TestSnapshotRoundTrip(t *testing.T) {
	pub, salt := recoveryKey(t)
	for _, named := range []bool{false, true} {
		dir, data := snapshot(t, named)
		if ok, err := Matches(dir, strings.Repeat("0", 64)); ok || err != nil {
			t.Fatal("matched other project", err)
		}
		if ok, err := Matches(dir, lineage); !ok || err != nil {
			t.Fatal("missing matching snapshot", err)
		}
		aborted, err := Prepare(dir, lineage, pub, salt)
		if err != nil {
			t.Fatal(err)
		}
		aborted.Close()
		assertRestored(t, dir, data)
		p, err := Prepare(dir, lineage, pub, salt)
		if err != nil {
			t.Fatal(err)
		}
		defer p.Close()
		for range 2 {
			if err = p.Commit(); err != nil {
				t.Fatal(err)
			}
		}
		p.Close()
		if ok, err := Matches(dir, lineage); ok || err != nil {
			t.Fatal("completed migration still pending", err)
		}
		if err = Committed(dir, lineage, p.ArchiveDigest(), salt); err != nil {
			t.Fatal(err)
		}
		if Committed(dir, lineage, lineage, salt) == nil || Committed(t.TempDir(), lineage, p.ArchiveDigest(), salt) == nil {
			t.Fatal("accepted wrong archive")
		}
		archive := filepath.Join(dir, Archive)
		encrypted, err := os.ReadFile(archive)
		if err != nil {
			t.Fatal(err)
		}
		for _, raw := range data {
			if bytes.Contains(encrypted, []byte(raw)) {
				t.Fatal("plaintext found")
			}
		}
		dst := filepath.Join(t.TempDir(), "restored")
		if err = Restore(archive, dst, "wrong"); !errors.Is(err, vault.ErrPassword) {
			t.Fatal("wrong password", err)
		}
		if files, _ := os.ReadDir(filepath.Dir(dst)); len(files) != 0 {
			t.Fatal("failed restore left files", files)
		}
		if err = Restore(archive, dst, secret); err != nil {
			t.Fatal(err)
		}
		if err = Restore(archive, dst, secret); !errors.Is(err, fs.ErrExist) {
			t.Fatal("unsafe overwrite", err)
		}
		assertRestored(t, dst, data)
		encrypted[len(encrypted)-1] ^= 1
		if err = os.WriteFile(archive, encrypted, 0600); err != nil {
			t.Fatal(err)
		}
		if Committed(dir, lineage, p.ArchiveDigest(), salt) == nil {
			t.Fatal("accepted damaged ciphertext")
		}
		damaged := filepath.Join(t.TempDir(), "broken")
		if Restore(archive, damaged, secret) == nil {
			t.Fatal("bad tag accepted")
		}
		if files, _ := os.ReadDir(filepath.Dir(damaged)); len(files) != 0 {
			t.Fatal("damaged archive left plaintext")
		}
	}
}

func TestInterruptedRetirement(t *testing.T) {
	pub, salt := recoveryKey(t)
	for _, phase := range []string{"journal", "retiring", "corrupt", "bad-journal", "final"} {
		t.Run(phase, func(t *testing.T) {
			dir, data := snapshot(t, true)
			p, err := Prepare(dir, lineage, pub, salt)
			if err != nil {
				t.Fatal(err)
			}
			defer p.Close()
			p.prepared = false
			if err = publish(p.root, stagedReceipt, Receipt); err != nil {
				t.Fatal(err)
			}
			if phase != "journal" {
				if err = publish(p.root, staged, Archive); err != nil {
					t.Fatal(err)
				}
				for name := range data {
					if phase == "final" || name == mainName {
						if err = p.root.Remove(name); err != nil {
							t.Fatal(err)
						}
					}
				}
			}
			p.Close()
			if ok, err := Matches(dir, lineage); err != nil || !ok {
				t.Fatal("recovery skipped", err)
			}
			if wrong, err := Prepare(dir, lineage, pub, make([]byte, 16)); err == nil {
				wrong.Close()
				t.Fatal("wrong recipient accepted")
			}
			if phase == "corrupt" || phase == "bad-journal" {
				file := Archive
				if phase == "bad-journal" {
					file = Receipt
				}
				if err = os.Truncate(filepath.Join(dir, file), 100); err != nil {
					t.Fatal(err)
				}
			}
			next, err := Prepare(dir, lineage, pub, salt)
			if err == nil {
				defer next.Close()
				if next.ArchiveDigest() != p.ArchiveDigest() {
					t.Fatal("archive replaced")
				}
				err = next.Commit()
			}
			if phase == "corrupt" || phase == "bad-journal" {
				if err == nil {
					t.Fatal("accepted damage")
				}
				if raw, err := os.ReadFile(filepath.Join(dir, objectName)); err != nil || string(raw) != data[objectName] {
					t.Fatal("original lost", err)
				}
				return
			}
			if err != nil {
				t.Fatal(err)
			}
			dst := filepath.Join(t.TempDir(), "space")
			if err = Restore(filepath.Join(dir, Archive), dst, secret); err != nil {
				t.Fatal(err)
			}
			assertRestored(t, dst, data)
		})
	}
}

func TestMissingSnapshotCannotPassAsUnrelated(t *testing.T) {
	dir := t.TempDir()
	if _, err := Matches(dir, lineage); err == nil {
		t.Fatal("unmounted project directory skipped")
	}
	if err := os.WriteFile(filepath.Join(dir, objectName), []byte("orphan content"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := Matches(dir, lineage); err == nil {
		t.Fatal("missing main skipped")
	}
	if err := os.WriteFile(filepath.Join(dir, "main-"+strings.Repeat("a", 64)), []byte("other project"), 0600); err != nil {
		t.Fatal(err)
	}
	if matched, err := Matches(dir, lineage); matched || err != nil {
		t.Fatal("matched different project", err)
	}
	if err := os.WriteFile(filepath.Join(dir, mainName), []byte("ambiguous"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := Matches(dir, lineage); err == nil {
		t.Fatal("accepted ambiguous snapshot")
	}
}

func TestNeverRetireUnexpectedFiles(t *testing.T) {
	pub, salt := recoveryKey(t)
	for _, change := range []string{objectName, staged, stagedReceipt, "unexpected.data"} {
		dir, data := snapshot(t, false)
		p, err := Prepare(dir, lineage, pub, salt)
		if err != nil {
			t.Fatal(err)
		}
		if err = os.WriteFile(filepath.Join(dir, change), []byte("late edit"), 0600); err != nil {
			t.Fatal(err)
		}
		if p.Commit() == nil {
			t.Fatal("did not detect change", change)
		}
		p.Close()
		if change != staged && change != stagedReceipt {
			data[change] = "late edit"
		}
		assertRestored(t, dir, data)
	}
	dir, _ := snapshot(t, true)
	if err := os.Symlink(filepath.Join(dir, mainName), filepath.Join(dir, "objects-"+strings.Repeat("a", 64)+".json")); err != nil {
		t.Skip(err)
	}
	if p, err := Prepare(dir, lineage, pub, salt); err == nil {
		p.Close()
		t.Fatal("accepted link")
	}
}

func TestVisitValidatesWholeStream(t *testing.T) {
	var valid bytes.Buffer
	w := tar.NewWriter(&valid)
	if err := w.WriteHeader(&tar.Header{Format: tar.FormatUSTAR, Typeflag: tar.TypeReg, Name: mainName, Size: 1}); err != nil {
		t.Fatal(err)
	}
	if _, err := w.Write([]byte("x")); err != nil {
		t.Fatal(err)
	}
	if err := w.Close(); err != nil {
		t.Fatal(err)
	}
	content := valid.Bytes()
	read := func(name string, size int64, src io.Reader) error {
		data, err := io.ReadAll(src)
		if err != nil || name != mainName || size != 1 || string(data) != "x" {
			t.Fatal("invalid record", name, size, err)
		}
		return nil
	}
	if err := Visit(bytes.NewReader(content), lineage, read); err != nil {
		t.Fatal(err)
	}
	for _, invalid := range [][]byte{
		content[:len(content)-1024], content[:len(content)-512], content[1024:],
		append(bytes.Clone(content), 0), append(bytes.Clone(content[:1024]), content...),
	} {
		if err := Visit(bytes.NewReader(invalid), lineage, read); err == nil {
			t.Fatal("accepted incomplete or duplicate snapshot")
		}
	}
	var oversized bytes.Buffer
	if err := tar.NewWriter(&oversized).WriteHeader(&tar.Header{Format: tar.FormatUSTAR, Typeflag: tar.TypeReg, Name: mainName, Size: maxSize + 1}); err != nil {
		t.Fatal(err)
	}
	if err := Visit(&oversized, lineage, read); !errors.Is(err, badBackup) {
		t.Fatal("oversized entry reached visitor")
	}
}

func TestRestrictedRestorePaths(t *testing.T) {
	pub, salt := recoveryKey(t)
	for _, name := range []string{"../outside", "identity.json", "main-" + strings.Repeat("0", 64), mainName} {
		var b, enc bytes.Buffer
		w := tar.NewWriter(&b)
		for _, entry := range []string{mainName, name} {
			if err := w.WriteHeader(&tar.Header{Typeflag: tar.TypeReg, Name: entry, Mode: 0600, Format: tar.FormatUSTAR}); err != nil {
				t.Fatal(err)
			}
		}
		if err := w.Close(); err != nil {
			t.Fatal(err)
		}
		_, forget, err := backupvault.Seal(&enc, &b, pub, salt, lineage)
		if err != nil {
			t.Fatal(err)
		}
		forget()
		src := filepath.Join(t.TempDir(), "malformed")
		if err = os.WriteFile(src, enc.Bytes(), 0600); err != nil {
			t.Fatal(err)
		}
		parent := t.TempDir()
		if Restore(src, filepath.Join(parent, "target"), secret) == nil {
			t.Fatal("accepted", name)
		}
		if files, err := os.ReadDir(parent); err != nil || len(files) != 0 {
			t.Fatal("unexpected output", files, err)
		}
	}
}
