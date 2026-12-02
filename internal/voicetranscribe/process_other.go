//go:build !windows

package voicetranscribe

import "os/exec"

func setRuntimeProcessOptions(cmd *exec.Cmd) {
	cmd.Env = []string{"PATH=/usr/bin:/bin", "LANG=C.UTF-8"}
}
