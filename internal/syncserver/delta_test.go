package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"io/fs"
	"os"
	"strings"
	"testing"

	"videron/internal/vault"
)

func deltaPath(raw []byte) string {
	name := sha256.New()
	io.WriteString(name, batchLineage+"/revisions/")
	name.Write(raw)
	return fmt.Sprintf(".videron-sync/%s/revisions/%x.json", batchLineage, name.Sum(nil))
}

func deltaExample(t *testing.T, n int) ([]byte, []byte) {
	t.Helper()
	notes := make([]string, n)
	for i := range notes {
		notes[i] = fmt.Sprintf("%x", sha256.Sum256([]byte(fmt.Sprint(i))))
	}
	doc := struct {
		Parents []string            `json:"parents"`
		Values  map[string]string   `json:"values"`
		Lists   map[string][]string `json:"lists"`
	}{nil, map[string]string{}, map[string][]string{"notes": notes}}
	base, err := json.Marshal(doc)
	if err != nil {
		t.Fatal(err)
	}
	doc.Parents = []string{apiBlob.FindStringSubmatch(deltaPath(base))[3]}
	notes[n/2] = strings.Repeat("a", 64)
	data, err := json.Marshal(doc)
	if err != nil {
		t.Fatal(err)
	}
	return base, data
}

func TestDeltaRoundTrip10kAndRestart(t *testing.T) {
	root := testRoot(t)
	h := &service{store: openTestStore(t, root), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	base, data := deltaExample(t, 10000)
	source, target := deltaPath(base), deltaPath(data)
	batchCall(t, h, batchRequest("PUT", "file?path="+source, base), 204)
	for _, query := range []string{"index", "index?view=summary", "index?limit=1"} {
		w := batchCall(t, h, batchRequest("GET", query, nil), 200)
		if w.Header().Get("X-Videron-Delta") != "1" {
			t.Fatal("index did not advertise delta encoding")
		}
	}
	before := h.store.cursor
	patch := makeRevisionDelta(base, data)
	if len(patch) <= deltaHeader || len(patch) > 1024 {
		t.Fatalf("unexpected encoding size %d for %d bytes", len(patch), len(data))
	}
	t.Logf("%d bytes for a %d-byte revision", len(patch), len(data))
	route := "delta?path=" + target + "&base=" + source
	w := batchCall(t, h, batchRequest("PUT", route, patch), 204)
	if h.store.cursor == before || w.Header().Get("X-Videron-Delta") != "1" ||
		w.Header().Get("ETag") != fmt.Sprintf("\"%x\"", sha256.Sum256(data)) {
		t.Fatal("publication omitted commit acknowledgement, event or full digest")
	}
	batchCall(t, h, batchRequest("PUT", route, patch), 412)
	// On cold restart force the server to restore its index before replying.
	h.store = openTestStore(t, root)
	w = batchCall(t, h, batchRequest("GET", route, nil), 200)
	got, code := applyRevisionDelta(base, w.Body.Bytes())
	if w.Header().Get("X-Videron-Delta") != "1" || code != 200 || !bytes.Equal(got, data) {
		t.Fatal("downloaded delta did not reconstruct the target")
	}
	w = batchCall(t, h, batchRequest("GET", "file?path="+target, nil), 200)
	if !bytes.Equal(w.Body.Bytes(), data) {
		t.Fatal("legacy client could not retrieve the full revision")
	}
	if len(h.store.paths) != 2 || h.store.files[target] != fmt.Sprintf("%x", sha256.Sum256(data)) {
		t.Fatal("index contains patch data or incorrect revision digest")
	}
}

func TestDeltaRejectsBrokenPatches(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	base, data := deltaExample(t, 200)
	source, target := deltaPath(base), deltaPath(data)
	route := "delta?path=" + target + "&base=" + source
	patch := makeRevisionDelta(base, data)
	batchCall(t, h, batchRequest("PUT", route, patch), 412)
	batchCall(t, h, batchRequest("PUT", "file?path="+source, base), 204)
	before := h.store.cursor
	batchCall(t, h, batchRequest("GET", route, nil), 412)
	for _, offset := range []int{0, sha256.Size} {
		corrupt := bytes.Clone(patch)
		corrupt[offset] ^= 0x80
		batchCall(t, h, batchRequest("PUT", route, corrupt), 412)
	}
	batchCall(t, h, batchRequest("PUT", "delta?path="+batchPath("revisions", 1)+"&base="+source, patch), 412)
	batchCall(t, h, batchRequest("PUT", route, make([]byte, maxDeltaBytes+1)), 413)
	tooMany := bytes.Repeat([]byte{0, 0, 0, 0, 0, 0, 0, 0, 32}, maxDeltaOps+1)
	for _, commands := range [][]byte{
		nil, {1}, {2, 0, 0, 0, 1, 'z'}, {1, 0, 0, 0, 0}, {1, 0, 0, 0, 2, 'x'},
		{0, 0, 0, 0, 0, 0, 0, 0, 0}, {0, 255, 255, 255, 255, 0, 0, 0, 1},
		{0, 0, 0, 0, 0, 0, 0, 0}, tooMany,
	} {
		bad := append(bytes.Clone(patch[:deltaHeader]), commands...)
		batchCall(t, h, batchRequest("PUT", route, bad), 400)
	}
	// A small request may repeatedly copy the same source range. Enforce
	// the output bound independently of the size and number of commands.
	huge := bytes.Repeat([]byte{'a'}, maxDeltaRevision)
	sum := sha256.Sum256(huge)
	large := append(sum[:], sum[:]...)
	large = append(large, 0, 0, 0, 0, 0)
	large = binary.BigEndian.AppendUint32(large, maxDeltaRevision)
	large = append(large, 0, 0, 0, 0, 0, 0, 0, 0, 1)
	if _, code := applyRevisionDelta(huge, large); code != 413 {
		t.Fatal("accepted expanded data beyond the output limit", code)
	}
	if len(h.store.paths) != 1 || h.store.cursor != before {
		t.Fatal("bad patches changed the index")
	}
}

func TestDeltaProjectAndLineage(t *testing.T) {
	c, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer c.close()
	id := strings.Repeat("a", 64)
	if status, err := c.create(projectInfo{id, "Delta"}); status != 201 || err != nil {
		t.Fatal(status, err)
	}
	h := &service{projects: c, token: "test"}
	prefix := "projects/" + id + "/"
	base, data := deltaExample(t, 128)
	a, b := deltaPath(base), deltaPath(data)
	route := "delta?path=" + b + "&base=" + a
	patch := makeRevisionDelta(base, data)
	for _, path := range []string{"main", prefix + "main"} {
		batchCall(t, h, batchRequest("PUT", path, []byte("main")), 204)
	}
	batchCall(t, h, batchRequest("PUT", prefix+"file?path="+a, base), 204)
	for _, method := range []string{"GET", "PUT"} {
		r := batchRequest(method, prefix+route, patch)
		r.Header.Del("Authorization")
		batchCall(t, h, r, 401)
		r = batchRequest(method, prefix+route, patch)
		r.Header.Set("X-Videron-Project", strings.Repeat("e", 64))
		batchCall(t, h, r, 400)
		r = batchRequest(method, prefix+route, patch)
		r.Header.Set("X-Videron-Lineage", strings.Repeat("e", 64))
		batchCall(t, h, r, 400)
		for _, bad := range []string{route + "&base=" + a, strings.Replace(route, a, b, 1),
			strings.Replace(route, "revisions", "objects", 1), strings.Replace(route, a, "../history", 1),
			strings.Replace(route, batchLineage, strings.Repeat("b", 64), 1)} {
			batchCall(t, h, batchRequest(method, prefix+bad, patch), 400)
		}
	}
	batchCall(t, h, batchRequest("POST", prefix+route, nil), 405)
	batchCall(t, h, batchRequest("PUT", route, patch), 412)
	r := batchRequest("PUT", prefix+route, patch)
	r.Header.Del("If-None-Match")
	batchCall(t, h, r, 428)
	w := batchCall(t, h, batchRequest("PUT", prefix+route, patch), 204)
	if w.Header().Get("X-Videron-Project") != id {
		t.Fatal("missing project confirmation")
	}
	batchCall(t, h, batchRequest("GET", route, nil), 412)
	batchCall(t, h, batchRequest("GET", prefix+route, nil), 200)
}

func TestDeltaFallbacksAndDurability(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	base, data := deltaExample(t, 128)
	a, b := deltaPath(base), deltaPath(data)
	route := "delta?path=" + b + "&base=" + a
	patch := makeRevisionDelta(base, data)
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	batchCall(t, h, batchRequest("PUT", "file?path="+a, base), 204)
	small, _ := deltaExample(t, 4)
	batchCall(t, h, batchRequest("PUT", "file?path="+deltaPath(small), small), 204)
	batchCall(t, h, batchRequest("GET", "delta?path="+deltaPath(small)+"&base="+a, nil), 413)
	if makeRevisionDelta(base, bytes.Repeat([]byte{'z'}, len(base))) != nil {
		t.Fatal("sent inefficient delta")
	}
	h.store.durability.syncDir = func(*os.Root, string) error { return fs.ErrPermission }
	batchCall(t, h, batchRequest("PUT", route, patch), 500)
	batchCall(t, h, batchRequest("GET", route, nil), 500)
	h.store.durability.syncDir = nil
	batchCall(t, h, batchRequest("PUT", route, patch), 412)
	batchCall(t, h, batchRequest("GET", route, nil), 200)
	key, err := vault.NewKey("temporary delta test")
	if err != nil {
		t.Fatal(err)
	}
	defer key.Forget()
	main, err := key.Seal("videron.space", "", []byte("main"))
	if err != nil {
		t.Fatal(err)
	}
	h.store = openTestStore(t, testRoot(t))
	batchCall(t, h, batchRequest("PUT", "main", main), 204)
	batchCall(t, h, batchRequest("PUT", route, patch), 413)
	batchCall(t, h, batchRequest("GET", route, nil), 413)
}

func TestDeltaRevocation(t *testing.T) {
	id, err := newIdentity()
	if err != nil {
		t.Fatal(err)
	}
	d, err := openDeviceRegistry(testRoot(t), id)
	if err != nil {
		t.Fatal(err)
	}
	device, err := d.register("Temporary", "")
	if err != nil {
		t.Fatal(err)
	}
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	base, data := deltaExample(t, 128)
	a, b := deltaPath(base), deltaPath(data)
	route := "delta?path=" + b + "&base=" + a
	patch := makeRevisionDelta(base, data)
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	batchCall(t, h, batchRequest("PUT", "file?path="+a, base), 204)
	h.devices = d
	r := batchRequest("PUT", route, nil)
	r.Header.Set("Authorization", "Bearer "+device.Token)
	r.Body = io.NopCloser(duringDeviceUpload(func(buf []byte) (int, error) {
		d.mu.Lock()
		delete(d.grants, device.DeviceID)
		d.mu.Unlock()
		return copy(buf, patch), io.EOF
	}))
	batchCall(t, h, r, 401)
	if len(h.store.paths) != 1 {
		t.Fatal("published data after revocation")
	}
}
