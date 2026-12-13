package syncclient

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"io"
	"net/http"
	"os"
	"strconv"
	"strings"

	"videron/internal/backupvault"
	"videron/internal/syncclient/protectwire"
	"videron/internal/vault"
)

var ErrProtectionUnsupported = errors.New("VD_SERVER_PROTECTION_UNSUPPORTED")
var ErrServerBackups = errors.New("VD_SERVER_BACKUPS")
var ErrBackupPolicyChanged = errors.New("VD_SERVER_BACKUP_POLICY_CHANGED")

type BackupPolicy struct {
	Mode  string `json:"mode"`
	Count int    `json:"count"`
}

func backupPolicyFromHeaders(h http.Header) (BackupPolicy, error) {
	mode, raw := h.Get("X-Videron-Backups"), h.Get("X-Videron-Backup-Count")
	n, err := strconv.ParseUint(raw, 10, 31)
	if len(h.Values("X-Videron-Backups")) != 1 || len(h.Values("X-Videron-Backup-Count")) != 1 ||
		err != nil || strconv.FormatUint(n, 10) != raw || (mode != "managed" && (mode != "none" || n != 0)) {
		return BackupPolicy{}, ErrProtectionUnsupported
	}
	return BackupPolicy{Mode: mode, Count: int(n)}, nil
}

// ProtectionPolicy is read before asking the user to confirm the operation.
func (p *Profile) ProtectionPolicy(ctx context.Context, c *http.Client) (BackupPolicy, error) {
	probe, err := p.requestContext(ctx, c, http.MethodGet, "/v1/protect", nil)
	if errors.Is(err, ErrSpaceMissing) {
		return BackupPolicy{}, ErrProtectionUnsupported
	}
	if err != nil {
		return BackupPolicy{}, err
	}
	probe.Body.Close()
	if probe.StatusCode != http.StatusNoContent || probe.Header.Get("X-Videron-Protection") != protectwire.Version {
		return BackupPolicy{}, ErrProtectionUnsupported
	}
	return backupPolicyFromHeaders(probe.Header)
}

// Protect replaces a complete plaintext server snapshot with a prepared,
// independently verified encrypted working copy. The caller retains that copy
// until the outcome is known and switches the profile lineage after local commit.
func (p *Profile) Protect(c *http.Client, previous Manifest, dir, lineage string, read ReadRecord) error {
	_, err := p.ProtectWithBackups(c, previous, dir, lineage, read, nil, nil, BackupPolicy{})
	return err
}

// ProtectWithBackups negotiates the backup policy before streaming the project.
// The workspace key stays on this computer. Only the public wrapping key is
// disclosed, and only to a server configured to manage its old snapshots.
func (p *Profile) ProtectWithBackups(c *http.Client, previous Manifest, dir, lineage string, read ReadRecord, key *vault.Key, report func(string), expected BackupPolicy) (string, error) {
	if !ValidID(p.Lineage) || !ValidID(lineage) || lineage == p.Lineage || previous.Lineage != p.Lineage ||
		!ValidID(previous.Main) || previous.Summary || previous.Base != "" || previous.PageTotal != 0 ||
		previous.Files == nil || read == nil {
		return "", ErrChanged
	}
	policy, err := p.ProtectionPolicy(context.Background(), c)
	if err != nil {
		return "", err
	}
	if expected != (BackupPolicy{}) && policy != expected {
		return "", ErrBackupPolicyChanged
	}
	headers := make(http.Header)
	headers.Set("X-Videron-Protection", protectwire.Version)
	headers.Set("X-Videron-Backups", policy.Mode)
	headers.Set("X-Videron-Backup-Count", strconv.Itoa(policy.Count))
	if policy.Mode == "managed" {
		if key == nil {
			return "", ErrServerBackups
		}
		public, err := backupvault.Public(key)
		if err != nil {
			return "", err
		}
		headers.Set("X-Videron-Backup-Key", base64.RawStdEncoding.EncodeToString(public))
	}
	var name string
	if previous.ProjectName != nil {
		name = *previous.ProjectName
	}
	header := protectwire.Header{Previous: protectwire.Snapshot(previous.Lineage, previous.Main, name, previous.Files)}
	copy(header.Lineage[:], lineage)
	// One record at a time. Never stage a second archive of the user's history.
	pr, pw := io.Pipe()
	done := make(chan error, 1)
	var mainHash string
	go func() {
		err := sendProtection(pw, header, dir, lineage, read, &mainHash, key)
		pw.CloseWithError(err)
		if err == nil && policy.Count > 0 && report != nil {
			report("backups")
		}
		done <- err
	}()
	res, err := p.requestHeaders(context.Background(), c, http.MethodPut, "/v1/protect", pr, headers)
	pr.Close()
	sendErr := <-done
	if err == nil {
		res.Body.Close()
	}
	if sendErr != nil && !errors.Is(sendErr, io.ErrClosedPipe) {
		return "", sendErr
	}
	if err == nil {
		if receipt, e := backupPolicyFromHeaders(res.Header); e != nil || receipt != policy {
			// The project may have switched even though the backup receipt
			// is missing or contradicts the negotiated policy.
			return "", ErrOffline
		}
		if sendErr == nil && res.StatusCode == http.StatusNoContent && res.Header.Get("X-Videron-Protected") == mainHash {
			return policy.Mode, nil
		}
		err = ErrProtocol
	}
	if errors.Is(err, ErrServerBackups) {
		return "", err
	}
	// A connection can break after the server has already committed.
	if sendErr == nil && mainHash != "" && !errors.Is(err, ErrAuth) && !errors.Is(err, ErrProjectDeleted) && !errors.Is(err, ErrChanged) {
		m, checkErr := p.ManifestSummary(context.Background(), c)
		if checkErr != nil {
			return "", ErrOffline
		}
		if m.Lineage == lineage && m.Main == mainHash && m.PreviousLineage == previous.Lineage {
			return policy.Mode, nil
		}
	}
	return "", err
}

func sendProtection(w io.Writer, header protectwire.Header, dir, lineage string, read ReadRecord, mainHash *string, key *vault.Key) error {
	type record struct{ kind, id string }
	records := []record{{}}
	for _, kind := range []string{"objects", "revisions"} {
		path, err := HistoryDir(dir, lineage, kind, false)
		if err != nil {
			return err
		}
		entries, err := os.ReadDir(path)
		if err != nil {
			return err
		}
		for _, entry := range entries {
			id, ok := strings.CutSuffix(entry.Name(), ".json")
			if !ok || !ValidID(id) {
				continue
			}
			if !entry.Type().IsRegular() || len(records) >= protectwire.MaxRecords {
				return vault.ErrInvalid
			}
			records = append(records, record{kind, id})
		}
	}
	header.Count = uint32(len(records))
	if err := binary.Write(w, binary.BigEndian, header); err != nil {
		return err
	}
	var salt []byte
	var size int64
	for _, item := range records {
		raw, err := read(dir, lineage, item.kind, item.id)
		if err != nil {
			return err
		}
		size += int64(len(raw))
		if size > protectwire.MaxBytes || int64(len(raw)) > maxSyncBlob {
			clear(raw)
			return vault.ErrInvalid
		}
		current, err := protectwire.EnvelopeSalt(bytes.NewReader(raw), int64(len(raw)), item.kind == "")
		if err != nil || salt != nil && !bytes.Equal(current, salt) {
			clear(raw)
			return vault.ErrCorrupt
		}
		salt = current
		frame := protectwire.Record{Size: int64(len(raw)), Digest: sha256.Sum256(raw)}
		if item.kind == "" {
			// A mismatched public key would make the old backups unusable.
			// Authenticate the bootstrap before publishing the replacement.
			if key != nil {
				env, e := vault.ParseEnvelope(raw, "videron.space")
				if e == nil {
					var data []byte
					data, e = key.Open(env, "")
					clear(data)
				}
				if e != nil {
					clear(raw)
					return vault.ErrCorrupt
				}
			}
			frame.Kind, frame.ID = 'm', header.Lineage
			*mainHash = hex.EncodeToString(frame.Digest[:])
		} else {
			frame.Kind = item.kind[0]
			copy(frame.ID[:], item.id)
		}
		if err = binary.Write(w, binary.BigEndian, frame); err == nil {
			_, err = w.Write(raw)
		}
		clear(raw)
		if err != nil {
			return err
		}
	}
	return nil
}
