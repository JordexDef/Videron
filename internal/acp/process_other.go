//go:build !windows

package acp

func acpExecutable(path string, args []string) (string, []string, error) { return path, args, nil }
