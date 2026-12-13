package syncclient

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"

	"videron/internal/syncclient/backupwire"
)

var (
	ErrBackupsUnsupported = errors.New("VD_BACKUPS_UNSUPPORTED")
	ErrBackupMissing      = errors.New("VD_BACKUP_MISSING")
	ErrBackupInvalid      = errors.New("VD_BACKUP_INVALID")
)

func (p *Profile) backupRequest(ctx context.Context, c *http.Client, method, query string, body io.Reader) (*http.Response, error) {
	if !ValidID(p.Lineage) {
		return nil, ErrChanged
	}
	h := make(http.Header)
	h.Set("X-Videron-Lineage", p.Lineage)
	if body != nil {
		h.Set("Content-Type", "application/json")
	}
	res, err := p.requestHeaders(ctx, c, method, "/v1/backups"+query, body, h)
	if err != nil {
		return nil, err
	}
	if res.StatusCode != http.StatusOK || res.Header.Get("X-Videron-Backups-API") != "1" {
		res.Body.Close()
		return nil, ErrBackupsUnsupported
	}
	return res, nil
}

func (p *Profile) Backups(ctx context.Context, c *http.Client, create bool, change *backupwire.Policy) (backupwire.List, error) {
	var list backupwire.List
	var body io.Reader
	method := http.MethodGet
	if create {
		method = http.MethodPost
	}
	if change != nil {
		if !ValidID(change.Revision) || (create && change.Limit != 0) || (!create && (change.Limit < 1 || change.Limit > 30)) {
			return list, ErrChanged
		}
		if !create {
			method = http.MethodPatch
		}
		raw, err := json.Marshal(change)
		if err != nil {
			return list, err
		}
		body = bytes.NewReader(raw)
	} else if create {
		return list, ErrChanged
	}
	res, err := p.backupRequest(ctx, c, method, "", body)
	if err != nil {
		return list, err
	}
	defer res.Body.Close()
	if err = readResponseJSON(res.Body, 4<<20, &list); err != nil {
		return backupwire.List{}, err
	}
	if !ValidID(list.Revision) || list.Limit < 1 || list.Limit > 30 || list.Items == nil || len(list.Items) > backupwire.MaxItems {
		return backupwire.List{}, ErrProtocol
	}
	seen := make(map[string]bool, len(list.Items))
	for _, item := range list.Items {
		if !ValidID(item.ID) || seen[item.ID] || item.Size < 1 || item.Size > 70<<30 || item.Created <= 0 || item.Created > 253402300799999 ||
			(item.Kind != "auto" && item.Kind != "manual" && item.Kind != "maintenance") {
			return backupwire.List{}, ErrProtocol
		}
		seen[item.ID] = true
	}
	return list, nil
}

// Stream directly into the local verifier. No extraction paths, server profile
// links or cleartext copies are accepted from the catalog.
func (p *Profile) DownloadBackup(ctx context.Context, c *http.Client, id string, consume func(string, io.Reader) error) error {
	if !ValidID(id) {
		return ErrBackupMissing
	}
	res, err := p.backupRequest(ctx, c, http.MethodGet, "?id="+id, nil)
	if err != nil {
		return err
	}
	defer res.Body.Close()
	format := res.Header.Get("X-Videron-Backup-Format")
	if res.Header.Get("X-Videron-Backup-ID") != id || (format != "tar" && format != "vdb") || res.ContentLength > 70<<30 {
		return ErrProtocol
	}
	limited := &io.LimitedReader{R: res.Body, N: (70 << 30) + 1}
	if err = consume(format, limited); err != nil {
		return err
	}
	if limited.N <= 0 {
		return ErrProtocol
	}
	return nil
}
