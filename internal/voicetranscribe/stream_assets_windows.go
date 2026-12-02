package voicetranscribe

// Hold read-only Windows file handles between the digest check in Settings
// and the native load. File identity is rechecked on every call, so swapping a
// directory or library cannot reuse proof for the old files.
var streamVerifiedFiles verifiedModels

func streamVerification(_ bool) modelVerifier { return streamVerifiedFiles.verifier() }
func releaseStreamVerification()              { streamVerifiedFiles.release() }
