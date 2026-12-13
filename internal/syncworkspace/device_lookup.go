package syncworkspace

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"

	"videron/internal/syncclient"
	"videron/internal/workspacestore"
)

// WithLocalDevice reuses the most recently active local device grant for an
// authenticated server across working copies. Keep no separate secret cache.
func WithLocalDevice(ctx context.Context) context.Context {
	return syncclient.WithDeviceLookup(ctx, func(pin string) (string, error) {
		return localDevice(ctx, pin)
	})
}

func localDevice(ctx context.Context, pin string) (string, error) {
	var best *syncclient.Profile
	err := localProfiles(pin, func(_ string, p *syncclient.Profile) error {
		if p.DeviceID != "" && (best == nil || p.LastSync > best.LastSync) {
			best = p
		}
		return ctx.Err()
	})
	if err != nil {
		return "", err
	}
	if best != nil {
		return best.Token, nil
	}
	return "", nil
}

// UpdateDeviceCopies is called under the connection locks after a verified
// login. Older profiles may carry either the shared pairing or password token.
// Only change their grant, never their project, endpoint or sync preferences.
func UpdateDeviceCopies(previous, updated syncclient.Profile) error {
	if previous.Pin != updated.Pin || !syncclient.ValidID(updated.Pin) ||
		!syncclient.ValidID(updated.Token) || !syncclient.ValidID(updated.DeviceID) {
		return syncclient.ErrCode
	}
	return localProfiles(previous.Pin, func(path string, p *syncclient.Profile) error {
		if p.DeviceID != "" && p.Token != previous.Token {
			return nil
		}
		if p.DeviceID == updated.DeviceID && p.Token == updated.Token {
			return nil
		}
		p.DeviceID, p.Token = updated.DeviceID, updated.Token
		return writeProfile(path, *p)
	})
}

func localProfiles(pin string, visit func(string, *syncclient.Profile) error) error {
	path, err := workspacestore.CatalogPath()
	if err != nil {
		return err
	}
	dir := filepath.Join(filepath.Dir(path), "connections")
	entries, err := os.ReadDir(dir)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	for _, file := range entries {
		id, ok := strings.CutSuffix(file.Name(), ".key")
		if !ok || !syncclient.ValidID(id) || !file.Type().IsRegular() {
			continue
		}
		entry := filepath.Join(dir, file.Name())
		p, err := readProfile(entry)
		// An unrelated damaged connection must not block password verification.
		if err != nil || p == nil || p.Pin != pin {
			continue
		}
		if err := visit(entry, p); err != nil {
			return err
		}
	}
	return nil
}
