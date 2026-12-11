package touchid

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"time"

	"videron/internal/workspacestore"
)

const (
	maxSecretSize  = 4096
	maxWrappedSize = 16384
)

func Available() bool {
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	_, err := run(ctx, "available", "", nil)
	return err == nil
}

func accountID(account string) string {
	hash := sha256.Sum256([]byte("Videron Touch ID v1\x00" + account))
	return hex.EncodeToString(hash[:])
}

func credentialPath(configDir, account string) string {
	return filepath.Join(configDir, "touch-id", accountID(account)+".sealed")
}

func Exists(configDir, account string) bool {
	if configDir == "" || account == "" {
		return false
	}
	info, err := os.Lstat(credentialPath(configDir, account))
	return err == nil && info.Mode().IsRegular() && info.Size() > 0 && info.Size() <= maxWrappedSize
}

func Store(ctx context.Context, configDir, account string, secret []byte) error {
	if configDir == "" || account == "" || len(secret) == 0 || len(secret) > maxSecretSize {
		return ErrFailed
	}
	data, err := run(ctx, "seal", accountID(account), secret)
	if err != nil {
		return err
	}
	if len(data) == 0 || len(data) > maxWrappedSize {
		return ErrFailed
	}
	path := credentialPath(configDir, account)
	if err := os.MkdirAll(filepath.Dir(path), 0700); err != nil {
		return ErrFailed
	}
	_, err = workspacestore.WriteAtomicInDir(path, data, ".touch-id-*", func(source, destination string) error {
		if ctx.Err() != nil {
			return ErrCancelled
		}
		return os.Rename(source, destination)
	})
	if err != nil && !errors.Is(err, ErrCancelled) {
		return ErrFailed
	}
	return err
}

func Load(ctx context.Context, configDir, account string) ([]byte, error) {
	if !Exists(configDir, account) {
		return nil, ErrMissing
	}
	file, err := os.Open(credentialPath(configDir, account))
	if err != nil {
		return nil, ErrMissing
	}
	defer file.Close()
	data, err := io.ReadAll(io.LimitReader(file, maxWrappedSize+1))
	if err != nil || len(data) == 0 || len(data) > maxWrappedSize {
		return nil, ErrFailed
	}
	secret, err := run(ctx, "open", accountID(account), data)
	if err != nil {
		return nil, err
	}
	if len(secret) == 0 || len(secret) > maxSecretSize {
		clear(secret)
		return nil, ErrFailed
	}
	return secret, nil
}

func Delete(configDir, account string) error {
	if configDir == "" || account == "" {
		return nil
	}
	err := os.Remove(credentialPath(configDir, account))
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return ErrFailed
	}
	return nil
}

type replyBuffer struct{ buffer bytes.Buffer }

func (reply *replyBuffer) Write(data []byte) (int, error) {
	if reply.buffer.Len()+len(data) > maxWrappedSize {
		return 0, ErrFailed
	}
	return reply.buffer.Write(data)
}

func run(ctx context.Context, operation, account string, input []byte) ([]byte, error) {
	if ctx.Err() != nil {
		return nil, ErrCancelled
	}
	executable, err := os.Executable()
	if err != nil {
		return nil, ErrUnavailable
	}
	helper := filepath.Join(filepath.Dir(executable), "..", "Helpers", "videron-touch-id")
	ctx, cancel := context.WithTimeout(ctx, time.Minute)
	defer cancel()
	command := exec.CommandContext(ctx, helper, operation, account)
	command.Stdin = bytes.NewReader(input)
	var reply replyBuffer
	command.Stdout = &reply
	err = command.Run()
	result := reply.buffer.Bytes()
	if ctx.Err() != nil {
		clear(result)
		return nil, ErrCancelled
	}
	if err == nil {
		return result, nil
	}
	clear(result)
	var exit *exec.ExitError
	if !errors.As(err, &exit) || exit.ExitCode() == 2 {
		return nil, ErrUnavailable
	}
	if exit.ExitCode() == 3 {
		return nil, ErrCancelled
	}
	return nil, ErrFailed
}
