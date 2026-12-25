// Compiled by server-test.ps1 as a test overlay in the real syncserver package.
// The data directory, identity and catalog belong only to this test process.
package syncserver

import (
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"io"
	"math/big"
	"net"
	"net/http"
	"os"
	"strings"
	"testing"
	"time"

	"golang.org/x/net/websocket"
	"videron/internal/syncclient"
)

// Trust stays within the fixture. The client must still authenticate the
// independent inner TLS connection using the origin's own certificate.
func fixtureTLS(t *testing.T) (tls.Certificate, *x509.Certificate) {
	t.Helper()
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	now := time.Now()
	parent := &x509.Certificate{
		Subject: pkix.Name{CommonName: "Disposable Videron test CA"}, SerialNumber: big.NewInt(1),
		NotBefore: now.Add(-time.Hour), NotAfter: now.Add(time.Hour),
		IsCA: true, BasicConstraintsValid: true, KeyUsage: x509.KeyUsageCertSign,
	}
	der, err := x509.CreateCertificate(rand.Reader, parent, parent, key.Public(), key)
	if err != nil {
		t.Fatal(err)
	}
	ca, err := x509.ParseCertificate(der)
	if err != nil {
		t.Fatal(err)
	}
	leafKey, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	leaf := &x509.Certificate{
		Subject: pkix.Name{CommonName: "Loopback relay"}, SerialNumber: big.NewInt(2),
		NotBefore: parent.NotBefore, NotAfter: parent.NotAfter,
		IPAddresses: []net.IP{net.IPv4(127, 0, 0, 1)}, KeyUsage: x509.KeyUsageDigitalSignature,
		ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
	}
	signed, err := x509.CreateCertificate(rand.Reader, leaf, ca, leafKey.Public(), key)
	if err != nil {
		t.Fatal(err)
	}
	return tls.Certificate{Certificate: [][]byte{signed}, PrivateKey: leafKey}, ca
}

func checkFixtureTunnel(t *testing.T, address string, ca *x509.Certificate, client syncclient.Profile) {
	t.Helper()
	cfg, err := websocket.NewConfig("wss://"+address+"/", "https://"+address)
	if err != nil {
		t.Fatal(err)
	}
	roots := x509.NewCertPool()
	roots.AddCert(ca)
	cfg.TlsConfig = &tls.Config{RootCAs: roots, MinVersion: tls.VersionTLS12}
	tr := &http.Transport{DialTLSContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
		ws, err := cfg.DialContext(ctx)
		if err != nil {
			return nil, err
		}
		ws.PayloadType = websocket.BinaryFrame
		conn := tls.Client(ws, syncclient.PinnedTLS(client.Pin))
		if err = conn.HandshakeContext(ctx); err != nil {
			ws.Close()
			return nil, err
		}
		return conn, nil
	}}
	defer tr.CloseIdleConnections()
	list, err := client.ListProjects(t.Context(), &http.Client{Transport: tr, Timeout: 5 * time.Second})
	if err != nil || len(list.Projects) != 2 || list.Projects[1].Name != "Studio" {
		t.Fatalf("loopback tunnel failed: %v", err)
	}
}

func TestRustSyncServerFixture(t *testing.T) {
	check := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	root := testRoot(t)
	password := os.Getenv("VIDERON_SERVER_PASSWORD")
	id, err := newIdentity()
	check(err)
	check(setIdentityPassword(root, id, strings.NewReader(password), io.Discard))
	cert, err := id.certificate()
	check(err)
	auth, err := id.enrollment()
	check(err)
	devices, err := openDeviceRegistry(root, id)
	check(err)
	protection := newFixtureProtection(t)
	projects, err := openProjectCatalogWithBackups(root, protection.backups)
	check(err)
	defer projects.close()
	status, err := projects.create(projectInfo{ID: strings.Repeat("a", 64), Name: "Studio"})
	check(err)
	if status != http.StatusCreated {
		t.Fatalf("cannot create test project (%d)", status)
	}
	svc := &service{projects: projects, devices: devices, enrollment: auth, landing: landingOff}
	address := "127.0.0.1:0"
	control := os.Getenv("VIDERON_SERVER_CONTROL")
	if control == "" {
		t.Fatal("missing temporary control file")
	}
	var server, edge *http.Server
	var edgeCert tls.Certificate
	var ca *x509.Certificate
	edgeAddress := "127.0.0.1:0"
	if os.Getenv("VIDERON_SERVER_TUNNEL") == "1" {
		edgeCert, ca = fixtureTLS(t)
		check(os.WriteFile(control+".der", ca.Raw, 0600))
	}
	done := make(chan error, 2)
	start := func() {
		ln, err := net.Listen("tcp4", address)
		check(err)
		address = ln.Addr().String()
		server = nativeServer(svc, cert)
		if protection.backups != "" {
			server.Handler = protection.wrap(server.Handler)
		}
		if os.Getenv("VIDERON_SERVER_NO_EVENTS") == "1" {
			// A relay may route the index and files but have no events route.
			next := server.Handler
			server.Handler = http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if strings.HasSuffix(r.URL.Path, "/events") {
					http.NotFound(w, r)
					return
				}
				next.ServeHTTP(w, r)
			})
		}
		if os.Getenv("VIDERON_SERVER_CLASSIC") == "1" {
			server.TLSConfig.CurvePreferences = []tls.CurveID{tls.X25519}
		}
		go func(s *http.Server) { done <- s.ServeTLS(ln, "", "") }(server)
		if ca != nil {
			relay, err := net.Listen("tcp4", edgeAddress)
			check(err)
			edgeAddress = relay.Addr().String()
			edge = &http.Server{
				Handler:           tunnelWeb{nativeAddr: address, landing: landingOff},
				TLSConfig:         &tls.Config{Certificates: []tls.Certificate{edgeCert}, MinVersion: tls.VersionTLS12, CurvePreferences: []tls.CurveID{tls.X25519}},
				ReadHeaderTimeout: 5 * time.Second,
			}
			go func(s *http.Server) { done <- s.ServeTLS(relay, "", "") }(edge)
		}
	}
	stop := func() {
		for _, s := range []*http.Server{edge, server} {
			if s == nil {
				continue
			}
			check(s.Close())
			if err := <-done; err != http.ErrServerClosed {
				t.Fatalf("unexpected server exit: %v", err)
			}
		}
		server, edge = nil, nil
	}
	defer stop()
	start()
	if ca != nil {
		check(os.WriteFile(control+".tunnel", []byte("https://"+edgeAddress), 0600))
	}
	if os.Getenv("VIDERON_SERVER_SELF_CHECK") == "1" {
		client, err := syncclient.VerifyCredentials(t.Context(), "https://"+address, password)
		check(err)
		c := client.Client()
		defer c.CloseIdleConnections()
		list, err := client.ListProjects(t.Context(), c)
		check(err)
		if client.Pin != id.pin() || len(list.Projects) != 2 || list.Projects[1].Name != "Studio" {
			t.Fatal("wrong identity or catalog")
		}
		if ca != nil {
			checkFixtureTunnel(t, edgeAddress, ca, client)
		}
	}
	check(os.WriteFile(control+".pair", []byte(id.pairing(address)), 0600))
	state := func(text string) { check(os.WriteFile(control+".state", []byte(text), 0600)) }
	state("on")
	ticker := time.NewTicker(50 * time.Millisecond)
	defer ticker.Stop()
	last := "on"
	for range ticker.C {
		command, err := os.ReadFile(control)
		if err != nil {
			if os.IsNotExist(err) {
				return
			}
			continue // The controlling client may still be writing.
		}
		mode := strings.TrimSpace(string(command))
		if mode == "" || mode == last {
			continue
		}
		last = mode
		switch mode {
		case "stop":
			return
		case "off":
			if server != nil {
				stop()
				state("off")
			}
		case "on":
			protection.fault.Store(0)
			if server == nil {
				start()
			}
			state("on")
		default:
			if protection.backups != "" && protection.command(t, projects, mode) {
				state(mode)
			}
		}
	}
}
