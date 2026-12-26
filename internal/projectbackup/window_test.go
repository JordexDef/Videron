package projectbackup

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestCommittedWindowSurvivesArchive(t *testing.T) {
	dir, data := snapshot(t, true)
	pub, salt := recoveryKey(t)
	raw, err := json.Marshal(HistoryWindow{Lineage: lineage, Version: strings.Repeat("a", 64), Retired: map[string][]string{strings.Repeat("b", 64): {}}})
	if err != nil {
		t.Fatal(err)
	}
	for _, invalid := range []string{
		strings.Replace(string(raw), lineage, strings.Repeat("f", 64), 1),
		strings.TrimSuffix(string(raw), "}") + `,"pending":{}}`,
		strings.TrimSuffix(string(raw), "}") + `,"version":"` + strings.Repeat("a", 64) + `"}`,
	} {
		if err := os.WriteFile(filepath.Join(dir, Window), []byte(invalid), 0600); err != nil {
			t.Fatal(err)
		}
		if p, err := Prepare(dir, lineage, pub, salt); err == nil {
			p.Close()
			t.Fatal("archived corrupt window")
		}
	}
	data[Window] = string(raw)
	if err := os.WriteFile(filepath.Join(dir, Window), raw, 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Prepare(dir, lineage, pub, salt)
	if err != nil {
		t.Fatal(err)
	}
	defer p.Close()
	if err := p.Commit(); err != nil {
		t.Fatal(err)
	}
	dst := filepath.Join(t.TempDir(), "restored")
	if err := Restore(filepath.Join(dir, Archive), dst, secret); err != nil {
		t.Fatal(err)
	}
	assertRestored(t, dst, data)
}
