package workspacestore_test

import (
	"bytes"
	"context"
	"encoding/base64"
	"errors"
	"flag"
	"image/png"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"time"

	"videron/internal/library"
	"videron/internal/notesession"
	"videron/internal/vault"
	"videron/internal/workspacestore"
)

var rollbackClient = flag.String("rollbackClient", "", "absolute path to the Rust rollback example")

func rustRollback(t *testing.T, stage string, data []byte) []byte {
	t.Helper()
	if !filepath.IsAbs(*rollbackClient) {
		t.Fatal("pass -RollbackClient to tools/interop.ps1")
	}
	ctx, cancel := context.WithTimeout(t.Context(), 2*time.Minute)
	defer cancel()
	cmd := exec.CommandContext(ctx, *rollbackClient, stage)
	cmd.Dir = t.TempDir()
	cmd.Stdin = bytes.NewReader(data)
	var diagnostic bytes.Buffer
	cmd.Stderr = &diagnostic
	raw, err := cmd.Output()
	if err != nil {
		t.Fatalf("Rust %s failed: %v\n%s", stage, err, diagnostic.String())
	}
	return raw
}

// In Videron, the two Excalidraw container texts become rectangle labels.
// Check the links by their imported IDs, which may differ from the source IDs.
func checkRollbackDrawing(t *testing.T, block any) {
	t.Helper()
	drawing, _ := block.(object)
	board, _ := drawing["board"].(object)
	elements, _ := board["elements"].([]any)
	if drawing["id"] != "rollback-excalidraw" || drawing["type"] != "drawing" || len(elements) != 5 {
		t.Fatal("expected the imported Flow drawing at the end of the note")
	}
	labels := map[string]string{}
	var start, end, heading string
	var cover bool
	for _, item := range elements {
		element, _ := item.(object)
		switch element["type"] {
		case "rect":
			id, _ := element["id"].(string)
			label, _ := element["label"].(string)
			if id == "" || label == "" {
				t.Fatal("Flow rectangle lost its ID or label")
			}
			labels[id] = label
		case "text":
			heading, _ = element["text"].(string)
		case "arrow":
			points, _ := element["points"].([]any)
			if len(points) < 2 {
				t.Fatal("Flow arrow lost its points")
			}
			from, _ := element["startBinding"].(object)
			to, _ := element["endBinding"].(object)
			start, _ = from["id"].(string)
			end, _ = to["id"].(string)
		case "image":
			src, _ := element["src"].(string)
			encoded, ok := strings.CutPrefix(src, "data:image/png;base64,")
			if !ok {
				t.Fatal("Flow image is not an embedded PNG")
			}
			img, err := png.Decode(base64.NewDecoder(base64.StdEncoding, strings.NewReader(encoded)))
			check(t, err)
			cover = img.Bounds().Dx() == 64 && img.Bounds().Dy() == 64
		}
	}
	if !cover || heading != "Обложка журнала" || labels[start] != "Эскиз" || labels[end] != "Публикация" {
		t.Fatal("Flow drawing lost its cover, heading, labels or arrow bindings")
	}
}

func checkRollbackBody(t *testing.T, n, reference object, title, caption, km string) {
	t.Helper()
	if n["title"] != title {
		t.Fatalf("unexpected title for %s", title)
	}
	blocks := n["body"].([]any)
	original := parse(t, encode(t, reference))["body"].([]any)
	if len(blocks) != len(original)+1 {
		t.Fatalf("%s: expected one additional drawing block", title)
	}
	checkRollbackDrawing(t, blocks[len(original)])
	blocks = blocks[:len(original)]
	image := original[2].(object)
	image["alt"] = caption
	image["fileName"] = "coast.png"
	image["displayWidth"] = float64(390)
	cells := original[3].(object)["board"].(object)["elements"].([]any)[0].(object)["cells"].(object)
	if cells["B4"] != "=SUM(B2:B3)" {
		t.Fatal("fixture no longer contains the expected formula")
	}
	cells["B3"] = km
	if !reflect.DeepEqual(blocks, original) {
		for i, b := range original {
			if i >= len(blocks) || !reflect.DeepEqual(b, blocks[i]) {
				t.Fatalf("%s: block %d changed", title, i)
			}
		}
		t.Fatalf("%s: block count changed", title)
	}
}

func rollback(t *testing.T, store *workspacestore.Store) {
	// All Go paths, including the configured catalog, resolve under t.TempDir.
	target := profile(t)
	journal := read(t, filepath.Join(*root, "fixtures", "journal", workspacestore.Filename))
	space := parse(t, string(journal))["space"].(object)
	delete(space, "_videronSync")
	notes := space["notes"].([]any)
	log := notes[0].(object)
	board := log["body"].([]any)[3].(object)["board"].(object)
	elements := board["elements"].([]any)
	table := elements[0].(object)
	if table["type"] != "table" || table["id"] != "plan" {
		t.Fatal("expected the journal table as the chart source")
	}
	board["elements"] = append(elements, object{
		"id": "rollback-chart", "type": "chart", "chartType": "bar",
		"tableId": table["id"], "range": "A1:B3", "x": 408, "y": 0, "w": 320, "h": 180,
	})
	visible := parse(t, encode(t, log))
	visible["id"] = "visible"
	visible["title"] = "Original public"
	const alias = "Старая подпись карты"
	const extension = "Private extension field"
	log["mapLabel"] = extension
	var keys notesession.NoteKeys
	defer keys.Clear()
	sealed, err := keys.Protect("log", encode(t, log), notePassword)
	check(t, err)
	wrapper := object{"sealed": sealed, "title": "", "plain": "", "weight": 0, "body": []any{}, "tags": []any{}}
	wrapper["mapLabel"] = alias
	for _, k := range []string{"id", "links", "x", "y", "pinned", "areaId", "opens", "created", "modified"} {
		wrapper[k] = log[k]
	}
	notes[0] = wrapper
	space["notes"] = append(notes, visible)
	archive := object{"name": "Архив", "notes": []any{}, "areas": []any{}}
	doc := object{"version": 3, "active": "personal", "language": "ru", "spaces": object{"personal": space, "archive": archive}}
	var original library.Library
	_, err = original.Load(store, func() {})
	check(t, err)
	check(t, original.ProtectProject(store, encode(t, doc), workspacePassword))
	original.Close()
	before := read(t, target)
	after := rustRollback(t, "edit", before)
	if bytes.Equal(after, before) || len(after) == 0 {
		t.Fatal("Rust did not publish its own copy")
	}
	if !bytes.Equal(before, read(t, target)) {
		t.Fatal("original Go catalog was changed")
	}
	for _, s := range []string{"Rust private", "Rust public", "Закрытая бухта", "Побережье", alias, extension} {
		if bytes.Contains(after, []byte(s)) {
			t.Fatal("cleartext found in protected catalog")
		}
	}
	t.Log("Go generated encrypted library. Rust recovered and published a separate copy.")
	// A real Go catalog reload with no session or active key left from migration.
	target = profile(t)
	check(t, os.WriteFile(target, after, 0600))
	for _, title := range []string{"Rust public", "Go after rollback"} {
		var old library.Library
		if _, err := old.Load(store, func() {}); !errors.Is(err, vault.ErrLocked) {
			t.Fatalf("expected locked Go catalog, got %v", err)
		}
		raw, err := old.UnlockProject(store, workspacePassword, func() {})
		check(t, err)
		current := parse(t, raw)
		pages := current["spaces"].(object)
		if current["active"] != "personal" || !reflect.DeepEqual(pages["archive"], archive) {
			t.Fatal("inactive space or selection changed")
		}
		records := pages["personal"].(object)["notes"].([]any)
		if len(records) != 3 {
			t.Fatalf("expected three notes, got %d", len(records))
		}
		byID := map[string]object{}
		for _, raw := range records {
			n := raw.(object)
			byID[n["id"].(string)] = n
		}
		if !reflect.DeepEqual(byID["scheme"]["board"], notes[1].(object)["board"]) {
			t.Fatal("untouched canvas changed")
		}
		checkRollbackBody(t, byID["visible"], log, title, "Побережье", "22")
		hidden := byID["log"]
		if _, ok := hidden["mapLabel"]; ok || bytes.Contains([]byte(raw), []byte(alias)) || bytes.Contains([]byte(raw), []byte(extension)) {
			t.Fatal("a protected map label was left outside the note")
		}
		if hidden["title"] != "" || len(hidden["body"].([]any)) != 0 || !reflect.DeepEqual(hidden["links"], log["links"]) {
			t.Fatal("wrapper or public links changed")
		}
		var restored notesession.NoteKeys
		plain, err := restored.Unlock("log", hidden["sealed"].(string), notePassword, func() bool { return true })
		restored.Clear()
		check(t, err)
		private := parse(t, plain)
		if private["legacyMapLabel"] != alias || private["mapLabel"] != extension {
			t.Fatal("private aliases changed during recovery or rollback")
		}
		checkRollbackBody(t, private, log, "Rust private", "Закрытая бухта", "31")
		if title == "Rust public" {
			byID["visible"]["title"] = "Go after rollback"
			check(t, old.Save(store, encode(t, current)))
		}
		old.Close()
		t.Logf("Go unlocked %q and protected note. PNG bytes, captions, edited cells, formulas, attachments, links and inactive space verified.", title)
	}
	rustRollback(t, "reopen", read(t, target))
	t.Log("Rust reopened the copy saved by Go.")
}
