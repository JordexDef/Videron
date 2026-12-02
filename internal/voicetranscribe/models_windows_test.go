package voicetranscribe

import (
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestVerifiedModelHandles(t *testing.T) {
	dir := t.TempDir()
	data := []byte("verified model")
	item := recognitionModel{filename: modelName, asset: asset{int64(len(data)), fmt.Sprintf("%x", sha256.Sum256(data))}}
	path := filepath.Join(dir, item.filename)
	if err := os.WriteFile(path, data, 0600); err != nil {
		t.Fatal(err)
	}
	var v verifiedModels
	defer v.release()
	check := v.verifier()
	if !check(dir, item) || !check(dir, item) {
		t.Fatal("valid pinned model failed verification")
	}
	if f, err := os.OpenFile(path, os.O_WRONLY, 0); err == nil {
		f.Close()
		t.Fatal("a cached verified file could be written")
	}
	other := t.TempDir()
	if err := os.WriteFile(filepath.Join(other, item.filename), make([]byte, len(data)), 0600); err != nil {
		t.Fatal(err)
	}
	if check(other, item) {
		t.Fatal("reused a digest for another file with the same name and size")
	}

	v.release()
	if !check(dir, item) {
		t.Fatal("an earlier request could no longer verify the file")
	}
	writer, err := os.OpenFile(path, os.O_WRONLY, 0)
	if err != nil {
		t.Fatalf("an earlier verifier re-acquired a read lock after cancellation: %v", err)
	}
	defer writer.Close()
	check = v.verifier()
	if !check(dir, item) {
		t.Fatal("a read-sharing writer prevented full verification")
	}
	if _, err := writer.WriteAt([]byte("X"), 0); err != nil {
		t.Fatal(err)
	}
	if check(dir, item) {
		t.Fatal("cached a verified result while a writable handle existed")
	}
}

func TestIdleModelHandlesReleased(t *testing.T) {
	dir := t.TempDir()
	data := []byte("a")
	item := recognitionModel{filename: activityName, asset: asset{1, fmt.Sprintf("%x", sha256.Sum256(data))}}
	path := filepath.Join(dir, item.filename)
	if err := os.WriteFile(path, data, 0600); err != nil {
		t.Fatal(err)
	}
	var v verifiedModels
	defer v.release()
	if !v.verifier()(dir, item) {
		t.Fatal("could not pin test model")
	}
	v.mu.Lock()
	v.expiry.Reset(time.Millisecond)
	v.mu.Unlock()
	until := time.Now().Add(2 * time.Second)
	for {
		if err := os.WriteFile(path, []byte("b"), 0600); err == nil {
			break
		} else if time.Now().After(until) {
			t.Fatalf("idle model remained locked: %v", err)
		}
		time.Sleep(time.Millisecond)
	}
	if v.verifier()(dir, item) {
		t.Fatal("accepted a modified model after expiry")
	}
}
