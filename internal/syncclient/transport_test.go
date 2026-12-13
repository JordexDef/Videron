package syncclient

import (
	"bytes"
	"context"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"encoding/hex"
	"errors"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/gorilla/websocket"
	relay "golang.org/x/net/websocket"

	"videron/internal/syncclient/synctest"
)

func TestSyncAddressDiscovery(t *testing.T) {
	for _, tc := range []struct {
		input, firstAddr, transport string
		count                       int
	}{
		{"sync.Example.net", "https://sync.example.net:443", TransportTunnel, 3},
		{"https://sync.example.net/", "https://sync.example.net:443", TransportTunnel, 3},
		{"https://SYNC.Example.net.:00443/", "https://sync.example.net:443", TransportTunnel, 2},
		{"192.168.5.6", "https://192.168.5.6:8743", TransportDirect, 3},
		{"localhost", "https://localhost:8743", TransportDirect, 3},
		{"2001:db8::1", "https://[2001:db8::1]:8743", TransportDirect, 3},
		{"https://[::1]:444/", "https://[::1]:444", TransportDirect, 2},
		{"example.net:443", "https://example.net:443", TransportTunnel, 2},
	} {
		got, err := serverEndpoints(tc.input)
		if err != nil || len(got) != tc.count || got[0] != (serverEndpoint{tc.firstAddr, tc.transport}) {
			t.Errorf("serverEndpoints(%q) = %v, %v", tc.input, got, err)
		}
	}
	for _, invalid := range []string{"", "http://example.net", "https://example.net:0", "example.net:65536", "user@example.net", "example.net:abcd", "example.net:", "example.net/start", "example.net#", "example.net?", "https://::1", "https://%65xample.net", "bad host"} {
		if _, err := serverEndpoints(invalid); !errors.Is(err, ErrAddress) {
			t.Errorf("accepted invalid address %q", invalid)
		}
	}
}

// The relay has a publicly trusted (test CA) HTTPS frontend. It accepts
// binary WebSocket messages and forwards their payload as TCP to the actual
// sync service, just like a Cloudflare published TCP application.
func TestPasswordThroughCloudflareTCP(t *testing.T) {
	const password = "tunnel test server password"
	origin := synctest.NewServer(t, password)
	expected, err := ParsePairCode(origin.Code)
	if err != nil {
		t.Fatal(err)
	}
	ctx := context.Background()
	directProfile, err := VerifyCredentials(ctx, origin.Addr, password)
	if err != nil || directProfile.Pin != expected.Pin {
		t.Fatal("could not verify the native sync listener", err)
	}
	ctx = WithDeviceLookup(ctx, func(pin string) (string, error) {
		if pin != directProfile.Pin {
			return "", ErrCert
		}
		return directProfile.Token, nil
	})
	var direct, upgrades, binaryBytes atomic.Int64
	var invalid atomic.Bool
	upgrader := websocket.Upgrader{}
	edge := httptest.NewUnstartedServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "" {
			invalid.Store(true)
		}
		if r.URL.Path != "/" || !websocket.IsWebSocketUpgrade(r) {
			body, _ := io.ReadAll(io.LimitReader(r.Body, 8192))
			if bytes.Contains(body, []byte(password)) || bytes.Contains(body, []byte(directProfile.Token)) {
				invalid.Store(true)
			}
			direct.Add(1)
			http.Error(w, "WebSocket upgrade required", http.StatusForbidden)
			return
		}
		ws, err := upgrader.Upgrade(w, r, nil)
		if err != nil {
			return
		}
		defer ws.Close()
		upstream, err := net.Dial("tcp", origin.Addr)
		if err != nil {
			return
		}
		defer upstream.Close()
		upgrades.Add(1)
		go func() {
			defer ws.Close()
			buf := make([]byte, 4096)
			for {
				n, err := upstream.Read(buf)
				if n > 0 && ws.WriteMessage(websocket.BinaryMessage, buf[:n]) != nil {
					return
				}
				if err != nil {
					return
				}
			}
		}()
		for {
			kind, payload, err := ws.ReadMessage()
			if err != nil {
				return
			}
			if kind != websocket.BinaryMessage || bytes.Contains(payload, []byte(password)) || bytes.Contains(payload, []byte(directProfile.Token)) {
				invalid.Store(true)
				return
			}
			binaryBytes.Add(int64(len(payload)))
			if _, err = upstream.Write(payload); err != nil {
				return
			}
		}
	}))
	// Force the outer layer to be classical. Strict sync must still work
	// because the independent inner connection negotiated a hybrid group.
	edge.TLS = &tls.Config{MaxVersion: tls.VersionTLS12}
	edge.StartTLS()
	defer edge.Close()
	roots := x509.NewCertPool()
	roots.AddCert(edge.Certificate())
	endpoints, err := serverEndpoints(edge.URL)
	if err != nil {
		t.Fatal(err)
	}
	tunnel := serverEndpoint{edge.URL, TransportTunnel}
	if _, err = verifyServerEndpoint(ctx, tunnel, password, nil, true); !errors.Is(err, ErrCert) {
		t.Fatal("accepted untrusted TLS on WebSocket edge", err)
	}
	p, err := discoverServer(ctx, endpoints, password, roots, false)
	if err != nil {
		t.Fatal(err)
	}
	if p.Transport != TransportTunnel || p.Pin != expected.Pin || p.Token != directProfile.Token || p.Address != edge.URL {
		t.Fatal("tunnel returned incorrect origin identity or transport")
	}
	if direct.Load() == 0 || upgrades.Load() < 2 || binaryBytes.Load() == 0 || invalid.Load() {
		t.Fatal("relay observed unexpected data or discovery skipped a transport")
	}
	p, err = discoverServer(ctx, endpoints, password, roots, true)
	if err != nil || !p.RequirePostQuantum || !p.PostQuantum || p.TLSVersion != "TLS 1.3" || p.KeyExchange == "" {
		t.Fatal("strict tunnel must authenticate and report the inner TLS exchange", err)
	}
	pinned := syncHTTPClient(PinnedTLS(p.Pin), []string{TransportDirect, TransportTunnel}, roots, true)
	defer pinned.CloseIdleConnections()
	p.Transport = TransportDirect
	if _, err = p.Manifest(pinned); err != nil {
		t.Fatal("paired client did not retry the tunnel after direct TLS pin mismatch", err)
	}
	if p.Transport != TransportTunnel {
		t.Fatal("Manifest did not record the tunnel used after fallback")
	}
	p.Lineage = strings.Repeat("a", 64)
	payload := bytes.Repeat([]byte("a sync payload spanning multiple TLS records\n"), 8000)
	if err = p.upload(pinned, "/v1/main", payload); err != nil {
		t.Fatal("streaming upload", err)
	}
	resp, err := p.request(pinned, http.MethodGet, "/v1/main", nil)
	if err != nil {
		t.Fatal("streaming download", err)
	}
	got, err := io.ReadAll(resp.Body)
	resp.Body.Close()
	if err != nil || !bytes.Equal(got, payload) {
		t.Fatal("streaming download changed the stored data", err)
	}
	wrongPin := syncHTTPClient(PinnedTLS(strings.Repeat("0", 64)), []string{TransportTunnel}, roots, true)
	defer wrongPin.CloseIdleConnections()
	p.Transport = TransportDirect
	if _, err = p.Manifest(wrongPin); !errors.Is(err, ErrCert) {
		t.Fatal("tunnel accepted incorrect origin pin", err)
	}
	if p.Transport != TransportDirect {
		t.Fatal("failed origin verification changed the last successful transport")
	}
	if invalid.Load() {
		t.Fatal("relay received a plaintext credential or a non-binary frame")
	}
}

func TestStrictOriginPolicy(t *testing.T) {
	for _, tc := range []struct {
		name    string
		version uint16
		curve   tls.CurveID
		pq      bool
	}{
		{"TLS12", tls.VersionTLS12, tls.X25519, false},
		{"classical", tls.VersionTLS13, tls.X25519, false},
		{"X25519-hybrid", tls.VersionTLS13, tls.X25519MLKEM768, true},
		{"P256-hybrid", tls.VersionTLS13, tls.SecP256r1MLKEM768, true},
		{"P384-hybrid", tls.VersionTLS13, tls.SecP384r1MLKEM1024, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			// Enable both extra ML-KEM groups even on machines that override
			// Go's defaults. The simulator and client must offer the same set.
			t.Setenv("GODEBUG", "tlsmlkem=1,tlssecpmlkem=1")
			var requests atomic.Int32
			server := httptest.NewUnstartedServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if strings.HasPrefix(r.URL.Path, "/v1/") || r.Header.Get("Authorization") != "" {
					requests.Add(1)
				}
				w.WriteHeader(http.StatusNoContent)
			}))
			server.TLS = &tls.Config{MinVersion: tc.version, MaxVersion: tc.version, CurvePreferences: []tls.CurveID{tc.curve}}
			server.StartTLS()
			defer server.Close()
			hash := sha256.Sum256(server.Certificate().Raw)
			p := Profile{Address: server.URL, Pin: hex.EncodeToString(hash[:]), Token: "test-token"}
			request := func() error {
				client := p.Client()
				defer client.CloseIdleConnections()
				res, err := p.request(client, http.MethodGet, "/v1/events", nil)
				if err == nil {
					res.Body.Close()
				}
				return err
			}
			if err := request(); err != nil || p.KeyExchange != tc.curve.String() || p.PostQuantum != tc.pq || p.TLSVersion != tls.VersionName(tc.version) {
				t.Fatalf("compatibility exchange: group=%q pq=%v tls=%q err=%v", p.KeyExchange, p.PostQuantum, p.TLSVersion, err)
			}
			p.RequirePostQuantum = true
			err := request()
			if tc.pq {
				if err != nil || requests.Load() != 2 {
					t.Fatalf("strict hybrid exchange failed: %v", err)
				}
			} else {
				if !errors.Is(err, ErrPostQuantumRequired) || requests.Load() != 1 {
					t.Fatalf("strict classical exchange reached origin or wrong error: requests=%d err=%v", requests.Load(), err)
				}
				_, err = VerifyCredentialsWithServerPolicy(t.Context(), server.URL, "test-password", func(string) (bool, error) { return true, nil })
				if !errors.Is(err, ErrPostQuantumRequired) || requests.Load() != 1 {
					t.Fatalf("OPAQUE start on blocked origin: requests=%d err=%v", requests.Load(), err)
				}
			}
			p.Pin = strings.Repeat("0", 64)
			if err := request(); !errors.Is(err, ErrCert) {
				t.Fatalf("invalid identity classified as %v", err)
			}
		})
	}
}

func TestServerPolicyResolvedBeforeDiscovery(t *testing.T) {
	policyError := errors.New("policy read failed")
	var consulted []string
	_, err := VerifyCredentialsWithServerPolicy(t.Context(), "example.invalid", "no network should be attempted", func(address string) (bool, error) {
		consulted = append(consulted, address)
		if len(consulted) == 2 {
			return false, policyError
		}
		return true, nil
	})
	if !errors.Is(err, policyError) || len(consulted) != 2 || consulted[0] != "https://example.invalid:443" || consulted[1] != "https://example.invalid:8743" {
		t.Fatalf("failed to resolve distinct candidates before sending a login: %v, %v", consulted, err)
	}
}

func TestServerPolicySelectsOnlySavedOrigins(t *testing.T) {
	const known = "https://example.invalid:8743"
	requireKnown := func(address string) (bool, error) { return address == known, nil }
	got, strict, err := enrollmentEndpoints("example.invalid", requireKnown)
	want := []serverEndpoint{{known, TransportDirect}, {known, TransportTunnel}}
	if err != nil || !strict || !slices.Equal(got, want) {
		t.Fatalf("bare host must skip unenrolled :443 and keep both routes to :8743: %v %t %v", got, strict, err)
	}
	const other = "https://example.invalid:443"
	got, strict, err = enrollmentEndpoints(other, requireKnown)
	want = []serverEndpoint{{other, TransportTunnel}, {other, TransportDirect}}
	if err != nil || strict || !slices.Equal(got, want) {
		t.Fatalf("explicit port must keep independent policy: %v %t %v", got, strict, err)
	}
}

func TestHybridRelayCannotMaskClassicalOrigin(t *testing.T) {
	var requests, upgrades atomic.Int32
	origin := httptest.NewUnstartedServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		requests.Add(1)
		w.WriteHeader(http.StatusNoContent)
	}))
	origin.TLS = &tls.Config{CurvePreferences: []tls.CurveID{tls.X25519}}
	origin.StartTLS()
	defer origin.Close()

	edge := httptest.NewUnstartedServer(relay.Handler(func(ws *relay.Conn) {
		upgrades.Add(1)
		if !postQuantumExchange(ws.Request().TLS) {
			t.Error("test relay did not negotiate a hybrid group")
			return
		}
		upstream, err := net.Dial("tcp", origin.Listener.Addr().String())
		if err != nil {
			t.Error(err)
			return
		}
		defer upstream.Close()
		ws.PayloadType = relay.BinaryFrame
		go func() { _, _ = io.Copy(ws, upstream); ws.Close() }()
		_, _ = io.Copy(upstream, ws)
	}))
	edge.TLS = &tls.Config{CurvePreferences: []tls.CurveID{tls.X25519MLKEM768}}
	edge.StartTLS()
	defer edge.Close()
	roots := x509.NewCertPool()
	roots.AddCert(edge.Certificate())
	hash := sha256.Sum256(origin.Certificate().Raw)
	p := Profile{Address: edge.URL, Pin: hex.EncodeToString(hash[:]), Token: "test-token"}
	for _, strict := range []bool{false, true} {
		client := syncHTTPClient(PinnedTLS(p.Pin), []string{TransportTunnel}, roots, strict)
		resp, err := p.request(client, http.MethodGet, "/v1/events", nil)
		if resp != nil {
			resp.Body.Close()
		}
		client.CloseIdleConnections()
		if strict {
			if !errors.Is(err, ErrPostQuantumRequired) {
				t.Fatalf("strict classical origin returned %v", err)
			}
		} else if err != nil || p.KeyExchange != "X25519" || p.PostQuantum || p.Transport != TransportTunnel {
			t.Fatalf("wrong inner origin observation through a hybrid relay: %s %t %s %v", p.KeyExchange, p.PostQuantum, p.Transport, err)
		}
	}
	if requests.Load() != 1 || upgrades.Load() != 2 {
		t.Fatalf("unexpected traffic: origin=%d relay=%d", requests.Load(), upgrades.Load())
	}
}

func TestSyncServiceProcess(t *testing.T) { synctest.RunServerProcess(t) }
