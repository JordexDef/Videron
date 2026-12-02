package voicetranscribe

import (
	"path/filepath"
	"testing"

	"golang.org/x/sys/windows"
)

func TestStreamModelPathUsesWindowsFileCodePage(t *testing.T) {
	var name string
	switch windows.GetACP() {
	case 1251, 65001:
		name = "Тест модели"
	case 1252:
		name = "Données vocales"
	default:
		t.Skip("no non-ASCII fixture for this Windows code page")
	}
	path := filepath.Join(t.TempDir(), name)
	encoded, err := streamModelPath(path)
	if err != nil {
		t.Fatal(err)
	}
	wide := make([]uint16, len(path)+1)
	n, err := windows.MultiByteToWideChar(0, 0, encoded, -1, &wide[0], int32(len(wide)))
	if err != nil || windows.UTF16ToString(wide[:n]) != path {
		t.Fatalf("Windows could not reopen the model by its original name: %v", err)
	}
}
