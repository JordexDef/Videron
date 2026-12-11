package client

import (
	"encoding/base64"
	"os"
	"strings"

	"videron/frontend"
	"videron/internal/desktop"
	"videron/internal/noteexport"
	"videron/internal/workspacestore"
)

type SaveFileOptions struct {
	Title           string
	DefaultFilename string
	FilterName      string
	FilterPattern   string
}

// Earlier clients sent a language code instead of the translated dialog title.
func dialogTitle(value, russian, english string) string {
	switch value {
	case "ru", "":
		return russian
	case "en":
		return english
	default:
		return value
	}
}

func (a *App) PickFolder(title string) (string, error) {
	return a.hooks.PickFolder(a.runtimeContext(), dialogTitle(title, "Выберите папку", "Choose a folder"))
}

func (a *App) OpenFolder(path string) error {
	return desktop.OpenFolder(path)
}

// SaveDrawing writes only to a path chosen in the system Save As dialog.
func (a *App) SaveDrawing(payload, title string) (bool, error) {
	return a.saveFile([]byte(payload), ".drawing-*.tmp", SaveFileOptions{
		Title:           dialogTitle(title, "Сохранить рисунок", "Save drawing"),
		DefaultFilename: "Videron.excalidraw",
		FilterName:      "Excalidraw",
		FilterPattern:   "*.excalidraw",
	})
}

func (a *App) SaveLanguageTemplate(title string) (bool, error) {
	template, err := frontend.Files.ReadFile("languages/template.json")
	if err != nil {
		return false, err
	}
	return a.saveFile(template, ".language-*.tmp", SaveFileOptions{
		Title:           title,
		DefaultFilename: "Videron.language.json",
		FilterName:      "JSON",
		FilterPattern:   "*.json",
	})
}

// SaveNoteAttachment suggests a portable basename. Only the native picker
// supplies the actual output path. A lock revokes an outstanding Save As.
func (a *App) SaveNoteAttachment(name, data, title string) (bool, error) {
	const maxBytes = 16 << 20
	if a.hooks.SaveFile == nil {
		return false, noteexport.ErrWrite
	}
	generation := a.noteExportGeneration.Load()
	allowed := func() bool {
		a.mu.Lock()
		defer a.mu.Unlock()
		return a.canUnlockNote() && generation == a.noteExportGeneration.Load()
	}
	if !allowed() {
		return false, errLocked
	}
	if len(data) > base64.StdEncoding.EncodedLen(maxBytes) {
		return false, noteexport.ErrLimit
	}
	if strings.ContainsAny(data, "\r\n") || len(name) > 4096 {
		return false, noteexport.ErrFormat
	}
	payload, err := base64.StdEncoding.Strict().DecodeString(data)
	if err != nil {
		return false, noteexport.ErrFormat
	}
	if len(payload) > maxBytes {
		return false, noteexport.ErrLimit
	}
	name = noteexport.SuggestedFilename(name)
	target, err := a.hooks.SaveFile(a.runtimeContext(), SaveFileOptions{
		Title: dialogTitle(title, "Сохранить вложение", "Save attachment"), DefaultFilename: name,
		FilterName: "*.*", FilterPattern: "*.*",
	})
	if err != nil || target == "" {
		return false, err
	}
	if !allowed() {
		return false, errLocked
	}
	_, err = workspacestore.WriteAtomicInDir(target, payload, ".attachment-*.tmp", func(temp, dest string) error {
		a.mu.Lock()
		defer a.mu.Unlock()
		if !a.canUnlockNote() || generation != a.noteExportGeneration.Load() {
			return errLocked
		}
		return os.Rename(temp, dest)
	})
	return err == nil, err
}

func (a *App) saveFile(payload []byte, pattern string, options SaveFileOptions) (bool, error) {
	path, err := a.hooks.SaveFile(a.runtimeContext(), options)
	if err != nil || path == "" {
		return false, err
	}
	_, err = workspacestore.WriteAtomic(path, payload, pattern)
	return err == nil, err
}
