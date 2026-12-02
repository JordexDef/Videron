//go:build !windows && !linux && !darwin

package voicetranscribe

func releaseStreamVerification() {}
func streamVerification(bool) modelVerifier {
	return func(string, recognitionModel) bool { return false }
}
