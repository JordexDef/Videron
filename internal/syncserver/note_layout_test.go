package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"fmt"
	"strings"
	"testing"
)

func TestLayoutBatchVerifiesBeforePublishing(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	if batchCall(t, h, batchRequest("GET", "index?limit=1", nil), 200).Header().Get("X-Videron-Layout") != "1" {
		t.Fatal("not negotiated")
	}
	body := strings.Repeat("x", 16000)
	id := func(v string) string { return fmt.Sprintf("%x", sha256.Sum256([]byte(batchLineage+"/objects/"+v))) }
	path := func(v string) string { return ".videron-sync/" + batchLineage + "/objects/" + id(v) + ".json" }
	note := func(area string, x int) string {
		return fmt.Sprintf(`{"value":{"areaId":%q,"body":[{"text":%q}],"id":"n","x":%d,"y":0}}`, area, body, x)
	}
	src := note("a", 0)
	batchCall(t, h, batchRequest("PUT", "batch", framed(path(src), src)), 200)
	a, b := note("abc", 1), note("d", 2)
	patch := func(v string) string {
		lo, hi := noteLayoutBody([]byte(v))
		return string(binary.BigEndian.AppendUint32([]byte(id(src)), uint32(lo))) + v[:lo] + v[hi:]
	}
	send := func(data []byte, code int) []byte {
		r := batchRequest("PUT", "batch", data)
		r.Header.Set("X-Videron-Layout", "1")
		return batchCall(t, h, r, code).Body.Bytes()
	}
	raw := []byte(layoutPrefix + string(framed(path(a), patch(a), path(b), patch(b))))
	if len(raw) > 1024 {
		t.Fatal("body was retransmitted")
	}
	batchCall(t, h, batchRequest("PUT", "batch", raw), 400)
	send(raw[4:], 400)
	send([]byte(layoutPrefix+string(framed(path(a), patch(a), path(b), patch(a)))), 400)
	if len(h.store.paths) != 1 {
		t.Fatal("partially published an invalid batch")
	}
	if !bytes.Equal(send(raw, 200), []byte{1, 1}) || !bytes.Equal(send(raw, 200), []byte{0, 0}) {
		t.Fatal("unexpected receipt")
	}
	got := batchCall(t, h, batchRequest("POST", "batch", batchPaths(path(b), path(a), path(src))), 200)
	if !bytes.Equal(got.Body.Bytes(), framed(b, a, src)) {
		t.Fatal("logical records changed")
	}
}
