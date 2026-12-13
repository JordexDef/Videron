package syncclient

import (
	"bytes"
	"context"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"os"
	"time"

	"videron/internal/syncauth"
)

var (
	ErrProtocol = errors.New("VD_SERVER_PROTOCOL")
	ErrRate     = errors.New("VD_SERVER_RATE")
)

type loginMessage struct {
	Session       string `json:"session,omitempty"`
	Message       []byte `json:"message"`
	DeviceName    string `json:"deviceName,omitempty"`
	PreviousToken string `json:"previousToken,omitempty"`
}

// Only KE1, the blinded OPAQUE request, may use the provisional TLS
// connection. Neither a reusable credential nor raw password is sent there.
func postLogin(ctx context.Context, c *http.Client, address, route string, body loginMessage, result any) (*tls.ConnectionState, error) {
	raw, err := json.Marshal(body)
	if err != nil {
		return nil, err
	}
	defer clear(raw)
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, address+route, bytes.NewReader(raw))
	if err != nil {
		return nil, ErrAddress
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := c.Do(req)
	if err != nil {
		return nil, connectionError(err)
	}
	defer resp.Body.Close()
	switch resp.StatusCode {
	case http.StatusOK:
	case http.StatusUnauthorized, http.StatusForbidden:
		return nil, ErrAuth
	case http.StatusTooManyRequests:
		return nil, ErrRate
	default:
		return nil, ErrProtocol
	}
	if resp.TLS == nil || len(resp.TLS.PeerCertificates) == 0 {
		return nil, ErrCert
	}
	if err = readResponseJSON(resp.Body, 8192, result); err != nil {
		return nil, err
	}
	return resp.TLS, nil
}

func verifyServerEndpoint(ctx context.Context, endpoint serverEndpoint, password string, roots *x509.CertPool, requirePostQuantum bool) (Profile, error) {
	var empty Profile
	client, first, err := syncauth.Begin(password)
	if err != nil {
		return empty, ErrAuth
	}
	defer client.Close()
	defer clear(first)
	mode := []string{endpoint.transport}
	// The response is trusted only after OPAQUE authenticates the certificate
	// fingerprint in its transcript. Do not reuse this transport for KE3.
	probe := syncHTTPClient(&tls.Config{MinVersion: tls.VersionTLS12, InsecureSkipVerify: true}, mode, roots, requirePostQuantum)
	var reply loginMessage
	initialTLS, err := postLogin(ctx, probe, endpoint.address, "/v1/auth/start", loginMessage{Message: first}, &reply)
	probe.CloseIdleConnections()
	if err != nil {
		if errors.Is(err, ErrAuth) {
			// An unrelated HTTPS gateway may protect the same URL. Try the
			// tunnel or native port before reporting an enrollment failure.
			return empty, ErrProtocol
		}
		return empty, err
	}
	defer clear(reply.Message)
	if !serverHex.MatchString(reply.Session) || len(reply.Message) == 0 {
		return empty, ErrProtocol
	}
	hash := sha256.Sum256(initialTLS.PeerCertificates[0].Raw)
	pin := hex.EncodeToString(hash[:])
	last, err := client.Finish(reply.Message, pin)
	if err != nil {
		return empty, ErrAuth
	}
	defer clear(last)
	previous, err := lookupDevice(ctx, pin)
	if err != nil {
		return empty, err
	}
	hostname, _ := os.Hostname()
	secured := syncHTTPClient(PinnedTLS(pin), mode, roots, requirePostQuantum)
	defer secured.CloseIdleConnections()
	var credentials struct {
		Token    string `json:"token"`
		DeviceID string `json:"deviceId"`
	}
	finish := loginMessage{Session: reply.Session, Message: last, DeviceName: hostname, PreviousToken: previous}
	originTLS, err := postLogin(ctx, secured, endpoint.address, "/v1/auth/finish", finish, &credentials)
	if err != nil {
		return empty, err
	}
	if !serverHex.MatchString(credentials.Token) || (credentials.DeviceID != "" && !ValidID(credentials.DeviceID)) {
		return empty, ErrProtocol
	}
	p := Profile{Address: endpoint.address, Pin: pin, Token: credentials.Token, DeviceID: credentials.DeviceID, Transport: endpoint.transport, RequirePostQuantum: requirePostQuantum}
	p.observeOrigin(originTLS)
	manifest, err := p.ManifestSummary(ctx, secured)
	if errors.Is(err, ErrProjectDeleted) {
		// Authentication is valid even when there is no default project. The
		// ticket can list, create, or select the remaining named projects.
		p.ProjectDeleted = true
		return p, nil
	}
	if err != nil {
		return empty, err
	}
	p.Lineage, p.PreviousLineage = manifest.Lineage, manifest.PreviousLineage
	return p, nil
}

// VerifyCredentials discovers the server and uses its password exchange to establish a profile.
func VerifyCredentials(ctx context.Context, address, password string) (Profile, error) {
	return VerifyCredentialsWithServerPolicy(ctx, address, password, nil)
}

// VerifyCredentialsWithServerPolicy honors the stored origin policy during
// discovery, before either stage of password verification.
func VerifyCredentialsWithServerPolicy(ctx context.Context, address, password string, required func(address string) (bool, error)) (Profile, error) {
	endpoints, strict, err := enrollmentEndpoints(address, required)
	if err != nil {
		return Profile{}, err
	}
	return discoverServer(ctx, endpoints, password, nil, strict)
}

func enrollmentEndpoints(address string, required func(address string) (bool, error)) ([]serverEndpoint, bool, error) {
	endpoints, err := serverEndpoints(address)
	if err != nil || required == nil {
		return endpoints, false, err
	}
	seen := make(map[string]bool)
	var configured []serverEndpoint
	for _, endpoint := range endpoints {
		if seen[endpoint.address] {
			continue
		}
		seen[endpoint.address] = true
		strict, err := required(endpoint.address)
		if err != nil {
			return nil, false, err
		}
		if strict {
			// A bare hostname may locate unrelated servers on different
			// ports. Only reconnect to the explicitly configured origins.
			configured = append(configured, originRoutes(endpoint)...)
		}
	}
	if len(configured) != 0 {
		return configured, true, nil
	}
	return endpoints, false, nil
}

func discoverServer(ctx context.Context, endpoints []serverEndpoint, password string, roots *x509.CertPool, requirePostQuantum bool) (Profile, error) {
	// Prefer an error from a responding server over a failed alternate route.
	best := ErrOffline
	for _, endpoint := range endpoints {
		attempt, cancel := context.WithTimeout(ctx, 12*time.Second)
		p, err := verifyServerEndpoint(attempt, endpoint, password, roots, requirePostQuantum)
		cancel()
		if err == nil {
			return p, nil
		}
		switch {
		case errors.Is(err, ErrRate), errors.Is(err, ErrAuth):
			return Profile{}, err
		case errors.Is(err, ErrPostQuantumRequired):
			best = err
		case errors.Is(err, ErrProtocol):
			if best != ErrPostQuantumRequired {
				best = err
			}
		case errors.Is(err, ErrCert):
			if best == ErrOffline {
				best = err
			}
		case !errors.Is(err, ErrOffline):
			return Profile{}, err
		}
		if ctx.Err() != nil {
			break
		}
	}
	return Profile{}, best
}
