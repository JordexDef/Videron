package voicetranscribe

import (
	"os"
	"os/exec"
	"path/filepath"
	"syscall"

	"golang.org/x/sys/windows"
)

func setRuntimeProcessOptions(cmd *exec.Cmd) {
	system := os.Getenv("SystemRoot")
	cmd.Env = []string{"SystemRoot=" + system, "PATH=" + filepath.Join(system, "System32")}
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true, CreationFlags: windows.CREATE_NO_WINDOW}
}
