//go:build linux || darwin

package voicetranscribe

import (
	"path/filepath"
	"sync"

	"golang.org/x/sys/unix"
)

type streamStamp struct {
	device, inode uint64
	size          int64
	change, write unix.Timespec
	pin           asset
}

var streamStatusStamps sync.Map

func releaseStreamVerification() { streamStatusStamps.Clear() }

func streamVerification(statusOnly bool) modelVerifier {
	return func(root string, item recognitionModel) bool {
		path := filepath.Join(root, item.filename)
		var before, after unix.Stat_t
		if unix.Lstat(path, &before) != nil || before.Mode&unix.S_IFMT != unix.S_IFREG || before.Size != item.size {
			return false
		}
		stamp := streamStamp{uint64(before.Dev), before.Ino, before.Size, before.Ctim, before.Mtim, item.asset}
		// Metadata alone is only used to display a previously verified status.
		// A fresh native load always checks the digest on POSIX.
		if previous, ok := streamStatusStamps.Load(path); statusOnly && ok && previous == stamp {
			return true
		}
		if !validFile(path, item.asset) || unix.Lstat(path, &after) != nil ||
			before.Dev != after.Dev || before.Ino != after.Ino || before.Size != after.Size ||
			before.Ctim != after.Ctim || before.Mtim != after.Mtim {
			streamStatusStamps.Delete(path)
			return false
		}
		streamStatusStamps.Store(path, stamp)
		return true
	}
}
