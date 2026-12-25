// Injected into the Go package by sync-interop.ps1. Reuse its real replica
// transport fixtures and validators, including an isolated per-test cursor.
package workspacestore

import (
	"encoding/json"
	"flag"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

var rustSharedClient = flag.String("rustSharedClient", "", "temporary Rust fixture client")

func rustSharedDocument(t *testing.T, first string) string {
	t.Helper()
	note := func(id, title string, links []string) map[string]any {
		return map[string]any{
			"id": id, "type": "text", "title": title, "bodyVersion": 1,
			"body":  []any{map[string]any{"type": "paragraph", "runs": []any{map[string]string{"text": id}}}},
			"plain": id, "tags": []string{}, "links": links,
		}
	}
	raw, err := json.Marshal(map[string]any{
		"name": "Go Rust sync fixture", "areas": []any{},
		"notes": []any{note("first", first, []string{"second"}), note("second", "Initial B", []string{})},
	})
	if err != nil {
		t.Fatal(err)
	}
	return string(raw)
}

func TestVideronRustSharedFolder(t *testing.T) {
	if !filepath.IsAbs(*rustSharedClient) {
		t.Fatal("run tools/sync-interop.ps1")
	}
	for _, mode := range []string{"plain", "encrypted"} {
		t.Run(mode, func(t *testing.T) {
			password := ""
			if mode == "encrypted" {
				password = historyPassword
			}
			store := historyStore(t)
			goDir, rustDir := t.TempDir(), t.TempDir()
			run := func(stage string) string {
				t.Helper()
				cmd := exec.Command(*rustSharedClient, stage, rustDir)
				cmd.Env = append(os.Environ(), "VIDERON_RUST_SYNC_FIXTURE="+password)
				out, err := cmd.CombinedOutput()
				if err != nil {
					t.Fatalf("Rust %s: %v\n%s", stage, err, out)
				}
				head := strings.TrimSpace(string(out))
				if !validSyncID(head) {
					t.Fatalf("no Rust revision ID after %s: %q", stage, head)
				}
				return head
			}
			check := func(err error) {
				t.Helper()
				if err != nil {
					t.Fatal(err)
				}
			}
			goClient := createHistorySession(t, store, goDir, rustSharedDocument(t, "Initial A"), password)
			_, err := goClient.EnsureLineage()
			check(err)
			root := goClient.Head()
			// The one initial clone is the only delivery of Videron.space.
			deliverHistory(t, goDir, rustDir, true)
			check(goClient.SaveBranch(rustSharedDocument(t, "Go offline")))
			goHead := goClient.Head()
			rustHead := run("edit")
			if root == goHead || root == rustHead || goHead == rustHead {
				t.Fatal("expected independent offline branches")
			}

			deliverHistory(t, goDir, rustDir, false)
			merged := run("merge")
			deliverHistory(t, rustDir, goDir, false)
			revision, err := goClient.readRevision(merged)
			check(err)
			parents := []string{goHead, rustHead}
			slices.Sort(parents)
			if !slices.Equal(revision.Parents, parents) {
				t.Fatal("merged revision must retain both offline heads")
			}

			update, err := goClient.Poll(true, "")
			check(err)
			if update.Token != goHead+":"+merged {
				t.Fatal("Go did not discover the Rust merge")
			}
			wantHistoryDoc(t, update.Base, "Go offline", "Initial B")
			wantHistoryDoc(t, update.Remote, "Go offline", "Rust offline")
			plan, err := goClient.PrepareMerge(true, "")
			check(err)
			if !plan.Prepared || len(plan.Conflicts) != 0 || plan.Token != update.Token {
				t.Fatal("unexpected conflict or stale Go proposal")
			}
			patch, err := goClient.CommitMergeChoices(plan.Token, nil)
			check(err)
			if patch.Head != merged || goClient.Head() != merged {
				t.Fatal("Go failed to adopt the Rust revision")
			}
			wantHistoryDoc(t, goClient.Payload(), "Go offline", "Rust offline")

			// A fresh profile cannot mask a stale main file with its cursor.
			reopened, payload, err := historyStore(t).Open(goDir, password, nil)
			check(err)
			defer reopened.Key().Forget()
			wantHistoryDoc(t, payload, "Go offline", "Rust offline")
			idle, err := reopened.Poll(true, "")
			check(err)
			if idle.Token != "" || reopened.Head() != merged {
				t.Fatal("unexpected Go update after restart")
			}
			deliverHistory(t, goDir, rustDir, false)
			if run("verify") != merged {
				t.Fatal("Rust diverged after restart")
			}
		})
	}
}
