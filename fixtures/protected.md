# Protected storage interoperability

These are synthetic test files. The workspace and library password is `workspace-fixture-only`. Separately protected notes use `document-fixture-only`. Keep the originals unchanged.

| Input under `fixtures/protected` | Coverage |
| --- | --- |
| `v047/Videron.space` and `v047/library.json` | Byte-for-byte copies of the original Go compatibility fixtures under `internal/vault/testdata/v0.47.0`. Both files contain the protected note `compat-note` titled **Release 0.47**. |
| `encrypted/Videron.space` and `open/Videron.space` | Encrypted and unencrypted versions of the [journal](journal.md) with two revisions each. Both include the protected `log` note with a PNG, a table, a drawing and a CSV, plus the ordinary `scheme` canvas. Keep each adjacent `.videron-sync` directory with its workspace. |
| `library.json` | Encrypted personal library with the same two notes in the active `personal` space and a separate inactive `archive` space. |

## Run the round trip

Use PowerShell 7 from the Rust project root with Rust, Go and the original Go checkout in `../Videron`. Pass `-GoRoot` to the script for a different checkout.

```powershell
./tools/interop.ps1 -Mode Verify
$run = cargo run --locked --no-default-features --example roundtrip
if ($LASTEXITCODE) { throw 'Rust round trip failed' }
$dir = $run[0]
./tools/interop.ps1 -Mode Verify -Cases (Join-Path $dir edited) -Edited
./tools/interop.ps1 -Mode Verify -Cases (Join-Path $dir copies) -Edited -Standalone
```

The example writes disposable copies in `.local`. It changes each protected title to **Rust roundtrip** and adds 20 to its map x coordinate. It leaves a recovery journal, drops the session, reopens the same file with its original password when required and publishes the recovered edits for Go to verify. The example reopens encrypted files through session key handles. It switches the current library to the archive and back before the Go verification. The edited workspaces preserve their original protection mode. Detached copies are encrypted and start without a sync lineage.

For both library versions, Rust also changes the library password and a separate note password, removes library protection and checks the written file for the separately protected title. It restores the original passwords before the independent Go checks. See [the round trip](../examples/roundtrip.rs).

The script uses a Go test overlay to exercise the original store, library and note readers. It copies inputs into temporary directories and isolates the profile for each check. For tracked workspaces the verifier reconstructs every revision before `Poll`, compares the latest revision to the main file and checks that polling leaves the head unchanged. It compares document blocks and the canvas with the source journal, including encoded attachment data. Finally it saves each disposable copy through Go and opens it again.

In the `editor` case, Rust first saves the original five strokes inside an ordinary note and its password-protected counterpart. It then edits just the drawing in each note, adds a rectangle and a different bold caption, and recovers the checkpoint. The Go verifier reads the last two revisions, checks each original point and the drawing order after conversion, and confirms that the image, neighbouring table, attachment and other paragraphs survive. This tests the stored note and search text. The desktop editor exercises pointer gestures separately.

If `fresh/Videron.space` is present, the verifier also checks a journal whose `log` note was protected for the first time in Rust. It opens the note using the Go reader and compares all three older revisions with [the original journal](journal.md). **The three earlier snapshots still contain the original unprotected note.** Use synthetic inputs for this exercise.

To regenerate equivalent fixtures in a new directory, run `./tools/interop.ps1 -Mode Generate -Cases .local/new-protected`. The current Go writer generates fresh salts, nonces and revision IDs. The two v0.47.0 files keep their released bytes.
