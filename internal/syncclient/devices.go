package syncclient

import (
	"context"
	"errors"
	"net/http"
	"strings"
	"unicode"
)

var (
	ErrDeviceUnsupported = errors.New("VD_DEVICE_UNSUPPORTED")
	ErrDeviceRelogin     = errors.New("VD_DEVICE_RELOGIN")
	ErrDeviceCurrent     = errors.New("VD_DEVICE_CURRENT")
)

// Device is the public representation of a server-wide grant. Legacy denotes
// one shared grant for all pairing links and pre-device password sessions.
type Device struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	LastSeen int64  `json:"lastSeen"`
	Current  bool   `json:"current"`
	Legacy   bool   `json:"legacy"`
}

type lookupDeviceKey struct{}

// WithDeviceLookup supplies an existing device token only after OPAQUE
// authenticates the origin certificate. A rejected pin aborts enrollment.
func WithDeviceLookup(ctx context.Context, lookup func(pin string) (string, error)) context.Context {
	return context.WithValue(ctx, lookupDeviceKey{}, lookup)
}

func lookupDevice(ctx context.Context, pin string) (string, error) {
	lookup, _ := ctx.Value(lookupDeviceKey{}).(func(string) (string, error))
	if lookup == nil {
		return "", nil
	}
	return lookup(pin)
}

// VerifyDevice upgrades a shared credential after fresh password verification
// on the exact pinned origin. Preserve local project and sync metadata.
func (p Profile) VerifyDevice(ctx context.Context, password string) (Profile, error) {
	if !ValidID(p.Pin) || !strings.HasPrefix(p.Address, "https://") {
		return Profile{}, ErrCode
	}
	checked := WithDeviceLookup(ctx, func(pin string) (string, error) {
		if pin != p.Pin {
			return "", ErrCert
		}
		if ValidID(p.DeviceID) {
			return p.Token, nil
		}
		return lookupDevice(ctx, pin)
	})
	verified, err := discoverServer(checked, originRoutes(serverEndpoint{p.Address, p.Transport}), password, nil, p.RequirePostQuantum)
	if err != nil {
		return Profile{}, err
	}
	if verified.DeviceID == "" {
		return Profile{}, ErrDeviceUnsupported
	}
	p.Token, p.DeviceID, p.Transport = verified.Token, verified.DeviceID, verified.Transport
	p.TLSVersion, p.KeyExchange, p.PostQuantum = verified.TLSVersion, verified.KeyExchange, verified.PostQuantum
	return p, nil
}

func (p *Profile) ListDevices(ctx context.Context, c *http.Client) ([]Device, error) {
	resp, err := p.requestContext(ctx, c, http.MethodGet, "/v1/devices", nil)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, ErrProtocol
	}
	var result []Device
	if err := readResponseJSON(resp.Body, 64<<10, &result); err != nil {
		return nil, err
	}
	ids := make(map[string]bool)
	current, legacy := 0, 0
	for _, d := range result {
		if !ValidID(d.ID) || ids[d.ID] || d.LastSeen < 0 || len(d.Name) > 80 ||
			strings.ContainsFunc(d.Name, func(r rune) bool { return !unicode.IsPrint(r) }) {
			return nil, ErrProtocol
		}
		ids[d.ID] = true
		if d.Legacy {
			legacy++
			if d.Current {
				return nil, ErrProtocol
			}
		} else if strings.TrimSpace(d.Name) == "" || d.LastSeen == 0 {
			return nil, ErrProtocol
		}
		if d.Current {
			current++
			if p.DeviceID != "" && d.ID != p.DeviceID {
				return nil, ErrProtocol
			}
		}
	}
	if current != 1 || legacy > 1 {
		return nil, ErrProtocol
	}
	return result, nil
}

func (p *Profile) RevokeDevice(ctx context.Context, c *http.Client, id string) error {
	if !ValidID(id) {
		return ErrCode
	}
	if id == p.DeviceID {
		return ErrDeviceCurrent
	}
	resp, err := p.requestContext(ctx, c, http.MethodDelete, "/v1/devices/"+id, nil)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusNoContent {
		return ErrProtocol
	}
	return nil
}
