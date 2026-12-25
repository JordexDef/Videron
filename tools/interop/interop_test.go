package workspacestore_test

import (
	"encoding/json"
	"errors"
	"flag"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"videron/internal/library"
	"videron/internal/notesession"
	"videron/internal/vault"
	"videron/internal/workspacestore"
)

var (
	root       = flag.String("interopRoot", "", "Rust project")
	cases      = flag.String("interopCases", "", "fixture directory")
	mode       = flag.String("interopMode", "Verify", "Generate or Verify")
	edited     = flag.Bool("edited", false, "expect a Rust edit")
	standalone = flag.Bool("standalone", false, "expect detached encrypted files")
	policy     = vault.NewNoteValidator(nil)
)

const (
	workspacePassword = "workspace-fixture-only"
	notePassword      = "document-fixture-only"
	draftTitle        = "Схема пути · черновик"
)

type fixtureNote struct{}

func (*fixtureNote) UnmarshalJSON(data []byte) error { return policy.Validate(data) }

type object = map[string]any

func check(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func parse(t *testing.T, data string) object {
	t.Helper()
	var obj object
	check(t, json.Unmarshal([]byte(data), &obj))
	return obj
}

func encode(t *testing.T, obj object) string {
	t.Helper()
	data, err := json.Marshal(obj)
	check(t, err)
	return string(data)
}

func read(t *testing.T, path string) []byte {
	t.Helper()
	data, err := os.ReadFile(path)
	check(t, err)
	return data
}

// Each check must start without a catalog or a cursor left by a previous client.
func profile(t *testing.T) string {
	t.Helper()
	p := t.TempDir()
	for _, key := range []string{"APPDATA", "XDG_CONFIG_HOME", "HOME"} {
		t.Setenv(key, p)
	}
	path, err := workspacestore.CatalogPath()
	check(t, err)
	rel, err := filepath.Rel(p, path)
	check(t, err)
	if !filepath.IsLocal(rel) {
		t.Fatal("refusing to access a catalog outside the temporary profile")
	}
	check(t, os.MkdirAll(filepath.Dir(path), 0700))
	return path
}

func poll(t *testing.T, s *workspacestore.Session) {
	t.Helper()
	head := s.Head()
	u, err := s.Poll(true, "")
	check(t, err)
	if u.Token != "" || s.Head() == "" || (head != "" && s.Head() != head) {
		t.Fatalf("unexpected revision after Poll, before=%q after=%q token=%q", head, s.Head(), u.Token)
	}
}

func generate(t *testing.T, store *workspacestore.Store, dir string) {
	catalog := profile(t)
	check(t, os.Mkdir(dir, 0700))
	check(t, os.CopyFS(filepath.Join(dir, "v047"), os.DirFS("../vault/testdata/v0.47.0")))
	raw := read(t, filepath.Join(*root, "fixtures", "journal", workspacestore.Filename))
	space := parse(t, string(raw))["space"].(object)
	delete(space, "_videronSync")
	notes := space["notes"].([]any)
	log, scheme := notes[0].(object), notes[1].(object)
	var keys notesession.NoteKeys
	defer keys.Clear()
	sealed, err := keys.Protect("log", encode(t, log), notePassword)
	check(t, err)
	public := object{"sealed": sealed, "title": "", "plain": "", "weight": 0, "body": []any{}, "tags": []any{}}
	for _, k := range []string{"id", "links", "x", "y", "pinned", "areaId", "opens", "created", "modified"} {
		public[k] = log[k]
	}
	notes[0] = public
	current := encode(t, space)
	title := scheme["title"]
	scheme["title"] = draftTitle
	first := encode(t, space)
	scheme["title"] = title
	for name, pw := range map[string]string{"open": "", "encrypted": workspacePassword} {
		path := filepath.Join(dir, name)
		check(t, os.Mkdir(path, 0700))
		s, err := store.Create(path, first, pw)
		check(t, err)
		defer s.Key().Forget()
		poll(t, s)
		check(t, s.SaveBranch(current))
		poll(t, s)
	}
	var lib library.Library
	defer lib.Close()
	_, err = lib.Load(store, func() {})
	check(t, err)
	payload := object{"version": 3, "active": "personal", "language": "ru", "spaces": object{
		"personal": space, "archive": object{"name": "Архив", "notes": []any{}, "areas": []any{}},
	}}
	check(t, lib.ProtectProject(store, encode(t, payload), workspacePassword))
	check(t, os.WriteFile(filepath.Join(dir, "library.json"), read(t, catalog), 0600))
}

func TestVideronRustInterop(t *testing.T) {
	if *cases == "" || *root == "" {
		t.Fatal("use tools/interop.ps1")
	}
	store := workspacestore.New[fixtureNote]()
	if *mode == "Rollback" {
		rollback(t, store)
		return
	}
	if *mode == "Generate" {
		generate(t, store, *cases)
	}
	verify(t, store)
}

func verify(t *testing.T, store *workspacestore.Store) {
	temp := t.TempDir()
	check(t, os.CopyFS(temp, os.DirFS(*cases)))
	if *edited && !*standalone {
		t.Run("deletion", func(t *testing.T) {
			profile(t)
			s, current, err := store.Open(filepath.Join(temp, "deletion"), workspacePassword, nil)
			check(t, err)
			defer s.Key().Forget()
			history, err := s.InteropSnapshots()
			check(t, err)
			if len(history) != 4 || !reflect.DeepEqual(parse(t, current), parse(t, history[0])) {
				t.Fatalf("expected the restored head plus deletion and two old revisions, got %d revisions", len(history))
			}
			empty, ok := parse(t, history[1])["notes"].([]any)
			if !ok || len(empty) != 0 {
				t.Fatal("expected an empty note list in the intermediate revision")
			}
			validateSpace(t, parse(t, current), false, false, false)
			validateSpace(t, parse(t, history[2]), false, false, false)
			validateSpace(t, parse(t, history[3]), false, false, true)
			poll(t, s)
		})
		for _, fixture := range []struct {
			name     string
			count    int
			validate func(*testing.T, object)
		}{{"editor", 7, validateEditor}, {"canvas", 8, validateCanvas}} {
			t.Run(fixture.name, func(t *testing.T) {
				profile(t)
				path := filepath.Join(temp, fixture.name)
				s, current, err := store.Open(path, "", nil)
				check(t, err)
				defer s.Key().Forget()
				history, err := s.InteropSnapshots()
				check(t, err)
				if len(history) != fixture.count || !reflect.DeepEqual(parse(t, current), parse(t, history[0])) {
					t.Fatalf("expected %d revisions with the recovered edit at the head", fixture.count)
				}
				if fixture.name == "editor" {
					// Before editing the drawing, both notes still had the original strokes.
					validateEditorState(t, parse(t, history[1]), false)
				}
				space := parse(t, current)
				fixture.validate(t, space)
				poll(t, s)
				space["name"] = "Saved again by Go"
				check(t, s.SaveBranch(encode(t, space)))
				poll(t, s)
				reopened, next, err := store.Open(path, "", nil)
				check(t, err)
				defer reopened.Key().Forget()
				if !reflect.DeepEqual(space, parse(t, next)) {
					t.Fatal("Go save changed the edited workspace")
				}
				fixture.validate(t, parse(t, next))
			})
		}
	}
	names := []string{"v047", "encrypted", "open"}
	if _, err := os.Stat(filepath.Join(temp, "fresh", workspacestore.Filename)); err == nil {
		names = append(names, "fresh")
	} else if !errors.Is(err, os.ErrNotExist) {
		t.Fatal(err)
	}
	for _, name := range names {
		t.Run(name+"/space", func(t *testing.T) {
			profile(t)
			path := filepath.Join(temp, name)
			freshNote := name == "fresh"
			pw := workspacePassword
			if freshNote || (name == "open" && !*standalone) {
				pw = ""
			}
			s, data, err := store.Open(path, pw, nil)
			check(t, err)
			defer s.Key().Forget()
			if (s.Key() != nil) != (pw != "") {
				t.Fatal("unexpected space protection state")
			}
			if *standalone && !freshNote && s.Head() != "" {
				t.Fatal("detached export retains a sync revision")
			}
			current := parse(t, data)
			validateSpace(t, current, name == "v047", *edited && !freshNote, false)
			tracked := freshNote || (name != "v047" && !*standalone)
			if tracked {
				history, err := s.InteropSnapshots()
				check(t, err)
				expected := 2
				var original []string
				if freshNote {
					// Protecting the current note does not replace the three
					// unprotected revisions made by the original Go client.
					dir := t.TempDir()
					check(t, os.CopyFS(dir, os.DirFS(filepath.Join(*root, "fixtures", "journal"))))
					source, _, err := store.Open(dir, "", nil)
					check(t, err)
					original, err = source.InteropSnapshots()
					check(t, err)
					if len(original) != 3 {
						t.Fatal("expected three original journal revisions")
					}
					expected = 4
				} else if *edited {
					expected++
				}
				if len(history) != expected {
					t.Fatalf("expected %d revisions, found %d", expected, len(history))
				}
				for i, item := range history {
					past := parse(t, item)
					if i == 0 && !reflect.DeepEqual(current, past) {
						t.Fatal("manifest payload differs from the main file")
					}
					if i > 0 && freshNote {
						if !reflect.DeepEqual(past, parse(t, original[i-1])) {
							t.Fatalf("journal revision %d changed when protecting the note", i)
						}
					} else if i > 0 {
						validateSpace(t, past, false, false, i == len(history)-1)
					}
				}
				t.Logf("read %d complete snapshots before Poll, head %s", len(history), s.Head())
			}
			poll(t, s)
			current["name"] = "Saved again by Go"
			check(t, s.SaveBranch(encode(t, current)))
			poll(t, s)
			fresh, payload, err := store.Open(path, pw, nil)
			check(t, err)
			defer fresh.Key().Forget()
			if !reflect.DeepEqual(current, parse(t, payload)) {
				t.Fatal("Go save followed by Open changed the data")
			}
			poll(t, fresh)
		})
	}
	for _, name := range []string{"v047/library.json", "library.json"} {
		t.Run(name, func(t *testing.T) {
			target := profile(t)
			check(t, os.WriteFile(target, read(t, filepath.Join(temp, name)), 0600))
			var lib library.Library
			defer lib.Close()
			if _, err := lib.Load(store, func() {}); !errors.Is(err, vault.ErrLocked) {
				t.Fatalf("library must require a password, got %v", err)
			}
			raw, err := lib.UnlockProject(store, workspacePassword, func() {})
			check(t, err)
			catalog := parse(t, raw)
			spaces := catalog["spaces"].(object)
			old := name == "v047/library.json"
			if !old && (catalog["active"] != "personal" || catalog["language"] != "ru" || spaces["archive"].(object)["name"] != "Архив") {
				t.Fatal("library metadata or inactive space was lost")
			}
			validateSpace(t, spaces["personal"].(object), old, *edited, false)
			spaces["personal"].(object)["name"] = "Saved again by Go"
			check(t, lib.Save(store, encode(t, catalog)))
			lib.Close()
			var fresh library.Library
			defer fresh.Close()
			if _, err := fresh.Load(store, func() {}); !errors.Is(err, vault.ErrLocked) {
				t.Fatalf("expected locked library after saving, got %v", err)
			}
			latest, err := fresh.UnlockProject(store, workspacePassword, func() {})
			check(t, err)
			if !reflect.DeepEqual(catalog, parse(t, latest)) {
				t.Fatal("Go save followed by UnlockProject changed the data")
			}
		})
	}
}

// Verify the editor payload independently against Go's original journal,
// including unchanged inline binaries and both original and updated cells.
func validateEditor(t *testing.T, space object) {
	t.Helper()
	validateEditorState(t, space, true)
}

func validateEditorState(t *testing.T, space object, annotated bool) {
	t.Helper()
	notes := space["notes"].([]any)
	if len(notes) != 3 {
		t.Fatal("expected the original two notes and an additional protected note")
	}
	source := read(t, filepath.Join(*root, "fixtures", "journal", workspacestore.Filename))
	body := parse(t, string(source))["space"].(object)["notes"].([]any)[0].(object)["body"].([]any)
	body[0] = object{"type": "heading", "runs": []any{
		object{"text": "Карта ", "bold": true, "color": "#629db1"},
		object{"text": "#Маяк", "italic": true, "underline": true},
	}}
	table := body[3].(object)["board"].(object)["elements"].([]any)[0].(object)
	table["cells"].(object)["B3"] = "22"
	var keys notesession.NoteKeys
	defer keys.Clear()
	protected := notes[2].(object)
	if !reflect.DeepEqual(protected["links"], []any{"log"}) {
		t.Fatal("directed link on the protected note did not survive recovery or save")
	}
	if tags, _ := protected["tags"].([]any); len(tags) != 0 {
		t.Fatal("protected tags appeared on the public record")
	}
	raw, err := keys.Unlock(protected["id"].(string), protected["sealed"].(string), notePassword, func() bool { return true })
	check(t, err)
	for _, c := range []struct {
		note                 object
		title, task, caption string
	}{
		{notes[0].(object), "Editor", "Проверить маршрут", "Стоянка"},
		{parse(t, raw), "Private title", "Private body", "Private sketch"},
	} {
		body[1] = object{"type": "paragraph", "listStyle": "task-choice", "taskState": "done",
			"runs": []any{object{"text": c.task}}}
		blocks, _ := c.note["body"].([]any)
		if c.note["title"] != c.title || c.note["bodyVersion"] != float64(1) ||
			len(blocks) != len(body) || !reflect.DeepEqual(blocks[:4], body[:4]) ||
			!reflect.DeepEqual(blocks[5:], body[5:]) || !reflect.DeepEqual(c.note["tags"], []any{"маяк"}) {
			t.Fatalf("%s: formatted runs, task, tags, table or attachment changed", c.title)
		}
		if annotated {
			validateInline(t, body[4].(object), blocks[4].(object), c.caption)
			if !strings.Contains(c.note["plain"].(string), c.caption) {
				t.Fatalf("%s: missing inline drawing text in search summary", c.title)
			}
		} else if !reflect.DeepEqual(blocks[4], body[4]) {
			t.Fatal("legacy drawing changed before its first edit")
		}
	}
}

// Compare the upgraded inline board with the actual legacy geometry. Original
// samples are absolute, while pen points in a board use unit-box coordinates.
func validateInline(t *testing.T, original, block object, caption string) {
	t.Helper()
	if _, ok := block["strokes"]; ok || block["type"] != "drawing" || block["presentation"] != "drawing" ||
		block["width"] != original["width"] || block["height"] != original["height"] {
		t.Fatal("invalid inline drawing envelope")
	}
	board := block["board"].(object)
	items := board["elements"].([]any)
	strokes := original["strokes"].([]any)
	if board["version"] != float64(1) || len(items) != len(strokes)+2 {
		t.Fatal("unexpected board version or object count")
	}
	ids := map[string]bool{}
	for i, value := range items {
		e := value.(object)
		id, _ := e["id"].(string)
		if id == "" || ids[id] {
			t.Fatalf("missing or duplicate drawing ID at %d", i)
		}
		ids[id] = true
		if i >= len(strokes) {
			continue
		}
		old := strokes[i].(object)
		if e["type"] != old["tool"] || e["stroke"] != old["color"] || e["lineWidth"] != old["width"] {
			t.Fatalf("legacy stroke %d changed order or style", i)
		}
		uv := []any{[]any{0., 0.}, []any{1., 1.}}
		if old["tool"] == "pen" {
			uv = e["points"].([]any)
		}
		points := old["points"].([]any)
		if len(uv) != len(points) {
			t.Fatalf("legacy stroke %d changed sample count", i)
		}
		for j, sample := range points {
			p, q := sample.([]any), uv[j].([]any)
			x := e["x"].(float64) + q[0].(float64)*e["w"].(float64)
			y := e["y"].(float64) + q[1].(float64)*e["h"].(float64)
			if math.Abs(x-p[0].(float64)) > 1e-4 || math.Abs(y-p[1].(float64)) > 1e-4 {
				t.Fatalf("legacy stroke %d moved at sample %d", i, j)
			}
		}
	}
	rect, text := items[len(strokes)].(object), items[len(strokes)+1].(object)
	want := []any{object{"type": "paragraph", "runs": []any{object{"text": caption, "bold": true}}}}
	if rect["type"] != "rect" || rect["x"] != 80. || rect["w"] != 240. ||
		text["type"] != "text" || text["text"] != caption || !reflect.DeepEqual(text["body"], want) {
		t.Fatal("inline rectangle or formatted caption changed")
	}
}

func validateCanvas(t *testing.T, space object) {
	t.Helper()
	notes := space["notes"].([]any)
	if len(notes) != 4 {
		t.Fatal("expected the two original notes and two canvases")
	}
	private := notes[3].(object)
	if _, ok := private["board"]; ok {
		t.Fatal("protected canvas leaked its board")
	}
	var keys notesession.NoteKeys
	defer keys.Clear()
	raw, err := keys.Unlock(private["id"].(string), private["sealed"].(string), notePassword, func() bool { return true })
	check(t, err)
	for _, n := range []object{notes[2].(object), parse(t, raw)} {
		if n["type"] != "canvas" || !reflect.DeepEqual(n["body"], []any{}) ||
			!reflect.DeepEqual(n["tags"], []any{"маяк"}) || n["plain"] != "Курс #Маяк\nРасчёт\n12\n=A1*2\nОбложка журнала\nЭскиз\nПубликация" {
			t.Fatal("unexpected canvas envelope or summary")
		}
		board := n["board"].(object)
		elements := board["elements"].([]any)
		if board["background"] != "#fafafa" || board["version"] != float64(2) || len(elements) != 9 ||
			elements[0].(object)["x"] != float64(123) ||
			elements[1].(object)["angle"] != 12.5 ||
			elements[2].(object)["angle"] != -16.0 ||
			elements[3].(object)["angle"] != 90.0 ||
			elements[3].(object)["src"] != "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=" ||
			elements[1].(object)["body"].([]any)[0].(object)["taskState"] != "done" ||
			elements[2].(object)["cells"].(object)["B1"] != "=A1*2" {
			t.Fatal("canvas drawing, checkbox or formula changed")
		}
		run := elements[1].(object)["body"].([]any)[0].(object)["runs"].([]any)[0].(object)
		edge := elements[8].(object)
		if run["text"] != "Курс #Маяк" || run["bold"] != true ||
			!strings.HasPrefix(elements[4].(object)["src"].(string), "data:image/png;base64,") ||
			elements[5].(object)["frameBackground"] != "none" ||
			elements[6].(object)["label"] != "Эскиз" || elements[7].(object)["label"] != "Публикация" ||
			edge["startBinding"].(object)["id"] != elements[6].(object)["id"] ||
			edge["endBinding"].(object)["id"] != elements[7].(object)["id"] {
			t.Fatal("canvas replacement or imported Obsidian scene changed")
		}
	}
}

func validateSpace(t *testing.T, space object, old, renamed, draft bool) {
	t.Helper()
	id, title, x := "log", "Полевой журнал", float64(-118)
	if old {
		id, title, x = "compat-note", "Release 0.47", 0
	}
	if renamed {
		title = "Rust roundtrip"
		x += 20
	}
	notes := space["notes"].([]any)
	byID := map[string]object{}
	for _, n := range notes {
		note := n.(object)
		byID[note["id"].(string)] = note
	}
	public := byID[id]
	if public == nil || public["sealed"] == nil {
		t.Fatalf("protected note %s missing", id)
	}
	actual, _ := public["x"].(float64)
	t.Logf("note %s x=%v", id, public["x"])
	if actual != x {
		t.Errorf("%s x=%v, expected %v", id, actual, x)
	}
	var keys notesession.NoteKeys
	defer keys.Clear()
	raw, err := keys.Unlock(id, public["sealed"].(string), notePassword, func() bool { return true })
	check(t, err)
	note := parse(t, raw)
	if note["id"] != id || note["title"] != title {
		t.Fatalf("%s title or ID mismatch", id)
	}
	if old {
		if len(notes) != 1 || note["plain"] != "Meeting notes" || note["body"].([]any)[0].(object)["runs"].([]any)[0].(object)["text"] != "Meeting notes" {
			t.Fatal("unexpected legacy note")
		}
		return
	}
	if len(notes) != 2 || byID["scheme"] == nil {
		t.Fatal("expected journal and canvas")
	}
	source := read(t, filepath.Join(*root, "fixtures", "journal", workspacestore.Filename))
	refs := parse(t, string(source))["space"].(object)["notes"].([]any)
	log, scheme := refs[0].(object), refs[1].(object)
	if draft {
		scheme["title"] = draftTitle
	}
	if !reflect.DeepEqual(note["body"], log["body"]) || !reflect.DeepEqual(public["links"], log["links"]) {
		t.Fatal("journal text, PNG, CSV, table, drawing or link changed")
	}
	if !reflect.DeepEqual(byID["scheme"]["board"], scheme["board"]) || byID["scheme"]["title"] != scheme["title"] {
		t.Fatal("canvas title, board or embedded image changed")
	}
}
