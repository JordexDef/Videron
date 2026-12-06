package syncworkspace

import (
	"crypto/sha256"
	"errors"
	"fmt"
	"os"
	"path/filepath"

	"videron/internal/syncclient"
	"videron/internal/workspacestore"
)

// Keep the device's choice independently of any project, working copy or
// credential. Disconnecting or re-pairing must not silently relax the policy.
func policyPath(address string) (string, error) {
	endpoint, err := syncclient.CanonicalServerAddress(address)
	if err != nil {
		return "", err
	}
	catalog, err := workspacestore.CatalogPath()
	if err != nil {
		return "", err
	}
	id := sha256.Sum256([]byte(endpoint))
	return filepath.Join(filepath.Dir(catalog), "connections", fmt.Sprintf("%x.require-pq", id)), nil
}

func requiresPostQuantum(address string) (bool, error) {
	path, err := policyPath(address)
	if err != nil {
		return false, err
	}
	_, err = os.Stat(path)
	if errors.Is(err, os.ErrNotExist) {
		return false, nil
	}
	return err == nil, err
}

func storeTransportPolicy(address string, required bool) error {
	path, err := policyPath(address)
	if err != nil {
		return err
	}
	if required {
		_, err = workspacestore.WriteAtomic(path, []byte("required\n"), ".transport-policy-*.tmp")
	} else {
		err = os.Remove(path)
		if errors.Is(err, os.ErrNotExist) {
			return nil
		}
	}
	return err
}

func applyTransportPolicy(p *syncclient.Profile) error {
	required, err := requiresPostQuantum(p.Address)
	if err == nil {
		p.RequirePostQuantum = required
	}
	return err
}
