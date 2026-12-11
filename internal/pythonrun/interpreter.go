// Package pythonrun runs an explicitly selected Python note on this computer.
package pythonrun

import (
	"context"
	"errors"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	"videron/internal/processtree"
)

func interpreter(ctx context.Context) (string, error) {
	names := []string{"python3", "python"}
	if runtime.GOOS == "windows" {
		names = []string{"python.exe", "py.exe", "python3.exe"}
	} else if runtime.GOOS == "darwin" {
		// Apps opened from Finder don't necessarily inherit Homebrew's PATH.
		names = []string{"python3", "/opt/homebrew/bin/python3", "/usr/local/bin/python3", "python"}
	}
	var paths []string
	var appleShim bool
	for _, name := range names {
		path, err := exec.LookPath(name)
		if err != nil || !filepath.IsAbs(path) {
			continue
		}
		if runtime.GOOS == "darwin" && path == "/usr/bin/python3" {
			appleShim = true
			continue
		}
		paths = append(paths, path)
	}
	if appleShim {
		paths = append(paths, "/usr/bin/python3")
	}
	for _, path := range paths {
		args := []string{"-I", "-S", "-c", "import sys; sys.stdout.buffer.write(sys.executable.encode('utf-8')) if sys.version_info.major == 3 else sys.exit(1)"}
		if runtime.GOOS == "windows" && strings.EqualFold(filepath.Base(path), "py.exe") {
			args = append([]string{"-3"}, args...)
		}
		probe, cancel := context.WithTimeout(ctx, 3*time.Second)
		cmd := exec.CommandContext(probe, path, args...)
		processtree.Configure(cmd)
		cmd.WaitDelay = 200 * time.Millisecond
		data, err := cmd.Output()
		cancel()
		if ctx.Err() != nil {
			return "", ctx.Err()
		}
		// Resolve py.exe to its real interpreter so the program itself and
		// any processes it spawns are in our process group from the start.
		if executable := string(data); err == nil && filepath.IsAbs(executable) {
			return executable, nil
		}
	}
	return "", errors.New("python-not-found")
}

// Only the UTF-8 byte count travels in argv. Python reads precisely that
// many bytes first, leaving the same stdin open for subsequent input().
const bootstrap = `import sys, types, linecache, traceback
path = '<videron>'
source = sys.stdin.buffer.read(int(sys.argv[1])).decode('utf-8-sig')
linecache.cache[path] = (len(source), None, source.splitlines(True), path)
def report(kind, value, tb):
    traceback.print_exception(kind, value, tb.tb_next if tb and tb.tb_frame.f_code.co_filename == '<string>' else tb)
sys.excepthook = report
sys.argv = [path]
module = types.ModuleType('__main__')
module.__file__ = path
sys.modules['__main__'] = module
exec(compile(source, path, 'exec'), module.__dict__)
`
