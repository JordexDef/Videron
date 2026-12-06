package client

import (
	"errors"
	"testing"

	"videron/internal/syncclient"
)

func TestServerPostQuantumPolicySurvivesRejoinAndCoversOtherProjects(t *testing.T) {
	a, _ := testStore(t)
	const password = "Local transport test server"
	server := startPasswordTestService(t, password)
	login, err := a.VerifySyncServer(server.Addr, password)
	if err != nil {
		t.Fatal(err)
	}
	one, two := t.TempDir(), t.TempDir()
	for _, folder := range []string{one, two} {
		if err := a.CreateFolderSpace(folder, syncDoc("plan", "memo"), ""); err != nil {
			t.Fatal(err)
		}
	}
	if err := a.ConnectSpaceServer(one, login.Ticket); err != nil {
		t.Fatal(err)
	}
	project, err := a.CreateServerProject(login.Ticket, "Second")
	if err != nil {
		t.Fatal(err)
	}
	if err := a.ConnectSpaceServer(two, project.Ticket); err != nil {
		t.Fatal(err)
	}
	if err := a.SetServerRequirePostQuantum(one, true, "https://previous.invalid:443"); !errors.Is(err, syncclient.ErrChanged) {
		t.Fatal("stale checkbox modified a newly connected server", err)
	}
	if err := a.SetServerRequirePostQuantum(one, true, login.Address); err != nil {
		t.Fatal(err)
	}
	for _, folder := range []string{one, two} {
		if _, err := a.SyncSpaceServer(folder); err != nil {
			t.Fatal(err)
		}
		info, err := a.ServerConnection(folder)
		if err != nil || !info.RequirePostQuantum || !info.PostQuantum || info.KeyExchange == "" || info.TLSVersion != "TLS 1.3" {
			t.Fatalf("missing secure connection details: %+v, %v", info, err)
		}
	}
	for _, handle := range []string{server.Code, project.Ticket} {
		p, err := a.resolveServerTicket(handle)
		if err != nil || !p.RequirePostQuantum {
			t.Fatal("previous credential skipped strict policy", err)
		}
	}
	if _, err := a.ListServerProjects(project.Ticket); err != nil {
		t.Fatal(err)
	}
	if err := a.DisconnectSpaceServer(one); err != nil {
		t.Fatal(err)
	}
	if err := a.DisconnectSpaceServer(two); err != nil {
		t.Fatal(err)
	}
	b := new(App)
	if _, err := b.Load(); err != nil {
		t.Fatal(err)
	}
	again, err := b.VerifySyncServer(server.Addr, password)
	if err != nil || !again.RequirePostQuantum || !again.PostQuantum {
		t.Fatal("fresh login lost requirement", err)
	}
	if _, err := b.OpenFolderSpace(one, ""); err != nil {
		t.Fatal(err)
	}
	if err := b.ConnectSpaceServer(one, again.Ticket); err != nil {
		t.Fatal(err)
	}
	if err := b.SetServerRequirePostQuantum(one, false, again.Address); err != nil {
		t.Fatal(err)
	}
	p, err := b.resolveServerTicket(again.Ticket)
	if err != nil || p.RequirePostQuantum || p.Transport != syncclient.TransportDirect {
		t.Fatal("disabled policy not applied", err)
	}
}
