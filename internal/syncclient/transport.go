package syncclient

import (
	"context"
	"crypto/sha256"
	"crypto/subtle"
	"crypto/tls"
	"crypto/x509"
	"encoding/hex"
	"errors"
	"net"
	"net/http"
	"net/http/httptrace"
	"net/netip"
	"net/url"
	"strconv"
	"strings"
	"time"

	"golang.org/x/net/idna"
	"golang.org/x/net/websocket"
)

const (
	TransportDirect   = "direct"
	TransportTunnel   = "cloudflare"
	serverDialTimeout = 7 * time.Second
)

var (
	ErrAddress             = errors.New("VD_SERVER_ADDRESS")
	ErrPostQuantumRequired = errors.New("VD_SERVER_POST_QUANTUM_REQUIRED")
)

func postQuantumExchange(s *tls.ConnectionState) bool {
	if s.Version != tls.VersionTLS13 {
		return false
	}
	switch s.CurveID {
	case tls.X25519MLKEM768, tls.SecP256r1MLKEM768, tls.SecP384r1MLKEM1024:
		return true
	}
	return false
}

func (p *Profile) observeOrigin(s *tls.ConnectionState) {
	if s == nil {
		return
	}
	p.TLSVersion = tls.VersionName(s.Version)
	p.KeyExchange = s.CurveID.String()
	if s.CurveID == 0 && s.Version <= tls.VersionTLS12 {
		p.KeyExchange = "RSA"
	}
	p.PostQuantum = postQuantumExchange(s)
}

func connectionError(err error) error {
	switch {
	case errors.Is(err, ErrCert):
		return ErrCert
	case errors.Is(err, ErrPostQuantumRequired):
		return ErrPostQuantumRequired
	default:
		return ErrOffline
	}
}

type serverEndpoint struct {
	address   string
	transport string
}

// A configured origin keeps both carriers on the same host and port.
func originRoutes(first serverEndpoint) []serverEndpoint {
	second := serverEndpoint{first.address, TransportTunnel}
	if first.transport == TransportTunnel {
		second.transport = TransportDirect
	}
	return []serverEndpoint{first, second}
}

// CanonicalServerAddress returns the first discovery origin, including its
// port. Stored sync profiles pass an explicit port, which selects one origin.
func CanonicalServerAddress(address string) (string, error) {
	endpoints, err := serverEndpoints(address)
	if err != nil {
		return "", err
	}
	return endpoints[0].address, nil
}

// An explicit port applies to both transports. Bare hostnames also discover
// the standard Cloudflare HTTPS port and the native sync listener.
func serverEndpoints(input string) ([]serverEndpoint, error) {
	raw := strings.TrimSpace(input)
	if raw == "" || strings.ContainsAny(raw, "?#@%\\") {
		return nil, ErrAddress
	}
	if !strings.Contains(raw, "://") {
		if ip, err := netip.ParseAddr(raw); err == nil && ip.Is6() {
			raw = "[" + raw + "]"
		}
		raw = "https://" + raw
	}
	u, err := url.Parse(raw)
	if err != nil || u.Scheme != "https" || u.Hostname() == "" || (u.EscapedPath() != "" && u.EscapedPath() != "/") || strings.HasSuffix(u.Host, ":") {
		return nil, ErrAddress
	}
	host := u.Hostname()
	ip, ipErr := netip.ParseAddr(host)
	if ipErr == nil {
		host = ip.String()
	} else {
		host, err = idna.Lookup.ToASCII(host)
		if err != nil || strings.Trim(host, ".") == "" || strings.Contains(host, "..") || strings.HasPrefix(host, ".") || len(host) > 254 {
			return nil, ErrAddress
		}
		host = strings.ToLower(strings.TrimSuffix(host, "."))
	}
	// IPv6 authorities must be bracketed so a final hextet is never
	// silently interpreted as a port.
	if strings.Contains(u.Hostname(), ":") && !strings.HasPrefix(u.Host, "[") {
		return nil, ErrAddress
	}
	endpoint := func(port, transport string) serverEndpoint {
		return serverEndpoint{"https://" + net.JoinHostPort(host, port), transport}
	}
	port := u.Port()
	if port != "" {
		n, e := strconv.Atoi(port)
		if e != nil || n < 1 || n > 65535 {
			return nil, ErrAddress
		}
		port = strconv.Itoa(n)
		if port == "443" {
			return originRoutes(endpoint(port, TransportTunnel)), nil
		}
		return originRoutes(endpoint(port, TransportDirect)), nil
	}
	local := ipErr == nil || !strings.Contains(host, ".") || strings.HasSuffix(host, ".local")
	if local {
		return []serverEndpoint{endpoint("8743", TransportDirect), endpoint("443", TransportTunnel), endpoint("443", TransportDirect)}, nil
	}
	return []serverEndpoint{endpoint("443", TransportTunnel), endpoint("443", TransportDirect), endpoint("8743", TransportDirect)}, nil
}

// PinnedTLS verifies the origin against the certificate fingerprint established at pairing.
func PinnedTLS(pin string) *tls.Config {
	expected, _ := hex.DecodeString(pin)
	// The exact origin certificate is authenticated by a pairing link or by
	// the password exchange. The sync server uses a self-signed certificate.
	return &tls.Config{MinVersion: tls.VersionTLS12, InsecureSkipVerify: true, VerifyConnection: func(s tls.ConnectionState) error {
		if len(s.PeerCertificates) > 0 {
			got := sha256.Sum256(s.PeerCertificates[0].Raw)
			if subtle.ConstantTimeCompare(expected, got[:]) == 1 {
				return nil
			}
		}
		return ErrCert
	}}
}

// Dial the same binary WebSocket carrier as cloudflared access tcp. Edge TLS
// uses ordinary hostname and CA verification. Origin TLS runs inside it.
func dialSyncTunnel(ctx context.Context, address string, roots *x509.CertPool) (net.Conn, error) {
	config, err := websocket.NewConfig("wss://"+address+"/", "https://"+address)
	if err != nil {
		return nil, err
	}
	config.TlsConfig = &tls.Config{MinVersion: tls.VersionTLS12, RootCAs: roots}
	ws, err := config.DialContext(ctx)
	if err != nil {
		var dialErr *websocket.DialError
		if errors.As(err, &dialErr) {
			err = dialErr.Err
		}
		var certErr *tls.CertificateVerificationError
		if errors.As(err, &certErr) {
			return nil, ErrCert
		}
		return nil, err
	}
	ws.PayloadType = websocket.BinaryFrame
	return ws, nil
}

func syncHTTPClient(originTLS *tls.Config, modes []string, roots *x509.CertPool, requirePostQuantum bool) *http.Client {
	transport := &http.Transport{ResponseHeaderTimeout: 30 * time.Second}
	transport.DialTLSContext = func(ctx context.Context, network, addr string) (net.Conn, error) {
		host, _, err := net.SplitHostPort(addr)
		if err != nil {
			return nil, err
		}
		config := originTLS.Clone()
		config.ServerName = host
		var failure error = ErrOffline
		for _, mode := range modes {
			limit, cancel := context.WithTimeout(ctx, serverDialTimeout)
			var conn net.Conn
			if mode == TransportTunnel {
				conn, err = dialSyncTunnel(limit, addr, roots)
			} else {
				conn, err = (&net.Dialer{}).DialContext(limit, network, addr)
			}
			if err == nil {
				deadline, _ := limit.Deadline()
				conn.SetDeadline(deadline)
				secured := tls.Client(conn, config)
				err = secured.HandshakeContext(limit)
				if err == nil && requirePostQuantum {
					// Only the inner TLS connection reaches the origin. Check it
					// before handing the socket to net/http, including on fallback.
					s := secured.ConnectionState()
					if !postQuantumExchange(&s) {
						err = ErrPostQuantumRequired
					}
				}
				if err == nil {
					conn.SetDeadline(time.Time{})
					cancel()
					return secured, nil
				}
				conn.Close()
			}
			cancel()
			if errors.Is(err, ErrPostQuantumRequired) {
				failure = ErrPostQuantumRequired
			} else if errors.Is(err, ErrCert) && failure == ErrOffline {
				failure = ErrCert
			}
			if ctx.Err() != nil {
				return nil, ctx.Err()
			}
		}
		return nil, failure
	}
	return &http.Client{Transport: transport, Timeout: 4 * time.Minute, CheckRedirect: func(*http.Request, []*http.Request) error {
		return http.ErrUseLastResponse
	}}
}

// Client builds a transport that authenticates the origin on direct and tunnel routes.
func (p *Profile) Client() *http.Client {
	order := []string{TransportDirect, TransportTunnel}
	if p.Transport == TransportTunnel {
		order[0], order[1] = order[1], order[0]
	}
	return syncHTTPClient(PinnedTLS(p.Pin), order, nil, p.RequirePostQuantum)
}

// GotConn identifies the connection selected for this request, including
// pooled connections and dials that succeeded on the second transport.
func traceSyncTransport(ctx context.Context, mode *string) context.Context {
	return httptrace.WithClientTrace(ctx, &httptrace.ClientTrace{GotConn: func(info httptrace.GotConnInfo) {
		if conn, ok := info.Conn.(*tls.Conn); ok {
			switch conn.NetConn().(type) {
			case *net.TCPConn:
				*mode = TransportDirect
			case *websocket.Conn:
				*mode = TransportTunnel
			}
		}
	}})
}
