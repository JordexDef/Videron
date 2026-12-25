<h1 align="center">
  <img src="docs/media/videron.svg" alt="Videron" width="100%">
</h1>

<p align="center"><strong>A local-first notebook for writing, drawing and connecting ideas on a map.</strong></p>

<p align="center">
  <a href="https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2.exe"><img src="docs/media/windows.svg" height="48" alt="Download for Windows x64"></a> &nbsp;
  <a href="https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-macOS.dmg"><img src="docs/media/macos.svg" height="48" alt="Download for macOS &nbsp; Apple silicon + Intel"></a> &nbsp;
  <a href="https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-linux-amd64.tar.gz"><img src="docs/media/linux.svg" height="48" alt="Download for Linux x64"></a>
</p>

<p align="center">
  <a href="#download-videron-0562">All builds</a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="https://github.com/JordexDef/Videron/tree/rust">Rust Preview</a> ·
  <a href="README.ru.md">Русский</a>
</p>

![Videron's demo map and note tabs in a single view, with the dark theme on the left and the light theme on the right](docs/media/videron-map.png)

Give two notes the same tag to connect them. Zoom in to read a passage, or save a route to walk through several notes in order. Your notes stay on your computer unless you choose to sync them.

## Download Videron 0.56.2

The desktop app works on its own. Download Videron Sync only if you want to host a server.

| System | Desktop app | Videron Sync server |
| --- | --- | --- |
| Windows | [x64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2.exe) · [ARM64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-windows-arm64.exe) | [x64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-windows-amd64.exe) · [ARM64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-windows-arm64.exe) |
| macOS | [DMG for Apple silicon and Intel](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-macOS.dmg) | [Archive for Apple silicon and Intel](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-macOS-universal.tar.gz) |
| Linux | [x64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-linux-amd64.tar.gz) · [ARM64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-linux-arm64.tar.gz) | [x64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-linux-amd64.tar.gz) · [ARM64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-linux-arm64.tar.gz) |

[Latest release and SHA-256 checksums](https://github.com/JordexDef/Videron/releases/latest) · [Server setup](docs/server-setup.md)

**Rust preview** · [Try the native Windows x64 client](https://github.com/JordexDef/Videron/tree/rust) on a copy of your workspace. The downloads above are the stable Go version.

<details>
<summary><strong>Installation and first launch</strong></summary>

On Windows, run the desktop EXE. On macOS, open the DMG and drag Videron into Applications. On Linux, extract the desktop archive and run `./Videron` from that folder. The Linux builds target Ubuntu 24.04 with GTK 3 and WebKitGTK 4.1. If WebKitGTK is missing, install the runtime with `sudo apt install libwebkit2gtk-4.1-0`.

**First launch.** The app starts in Russian. Open **Настройки → Язык** (Settings → Language) and choose **English**. On the empty map, choose **Explore the demo** to try Videron in a separate space. You can install more languages in **Settings → Extensions**. [Language packs](docs/guide.md#language-packs)

</details>

## Working with notes

| In Videron | What you can do |
| --- | --- |
| [Map](docs/guide.md#use-the-map) | Open a folder as a map, drag it onto the tab bar and highlight search results in place. |
| [Quick notes](docs/guide.md#quick-notes) | Type or dictate a thought right on the map. The newest entry appears first. |
| [Canvas](docs/guide.md#canvas-notes-and-drawings) | Sketch a diagram, place text beside it and add a table with formulas. |
| [Data notes](docs/guide.md#data-notes) | Sort a CSV by column, remove duplicates, switch to text or run a Python script. |
| [Tasks and AI](docs/guide.md#ai-agents-and-notes) | Collect checklist items across notes. Give an MCP or ACP agent access to a specific idea. |
| [Import](docs/guide.md#import-notes) and [export](docs/guide.md#export-to-markdown-or-obsidian) | Bring in an Obsidian vault and export Markdown or ZIP with folders, links and images. |

<details>
<summary><strong>Shortcuts, drafts and workflows</strong></summary>

- **Capture a thought.** Type or dictate a quick entry directly on the map. Press **Esc** to put it aside, then choose **Drafts** on the map or in the list to resume. Drafts stay in memory, so save them before locking or quitting. [Quick notes](docs/guide.md#quick-notes)
- **Find a note in context.** Press **Ctrl+Shift+F** (**⌘⇧F** on Mac) to search the space. Press **Enter** to jump to a match or choose **Highlight on map** to see where the results are. [Search and filters](docs/guide.md#routes-charts-and-search)
- **Pick up where you left off.** Tabs remember your cursor and scroll position during the session. When titles match, tabs show the folder and, if needed, a number. Press **Ctrl+Shift+T** (**⌘⇧T** on Mac) to reopen a closed tab. [Tabs and navigation](docs/guide.md#tabs-and-navigation)
- **Organize notes.** Drag a folder window onto the tab strip. Switch between **Map** and **List** for the same folder. In the list, hold **Shift** and click to select a range, then use **Shift+↑/↓** to adjust it. [Folders and notes](docs/guide.md#folders-and-notes)
- **Write and draw.** Embed sketches, images, code blocks and tables in a text note or arrange them freely on a canvas. In a formula, drag across cells to insert a range. One undo removes the whole insertion. [Formulas and charts](docs/guide.md#formulas-and-charts)
- **Keep track of tasks.** Choose **Open tasks** in the sidebar to see unfinished checklist items and tasks linked to ideas. Select a row to jump to the original item, or choose **New checklist** to start one.
- **Work with data and scripts.** Open JSON, CSV or TSV in a data note. Sort by column, remove duplicates or select a cell and choose **Open in text** to edit the source. Run scripts with your installed Python 3. [Data notes](docs/guide.md#data-notes)
- **Move notes between apps.** Import an Obsidian vault, a ZIP archive or an Excalidraw file. Export a workspace as a Markdown folder or ZIP with its folders, relative links and images. [Import](docs/guide.md#import-notes) · [Export](docs/guide.md#export-to-markdown-or-obsidian)

**AI → Copy for AI** copies a note with its drawings and table formulas. Register a local MCP client once in **Settings → External agents**, then choose which idea it may read or manage tasks for. You can also launch an installed ACP agent from the note and track its tasks on the map. [AI agents and notes](docs/guide.md#ai-agents-and-notes)

</details>

## Encryption

Set a password for one note, your local library or an entire space. Videron uses **AES-256-GCM** and **Argon2id** for stored content. Sync supports **hybrid post-quantum key exchange** when both endpoints negotiate it.

<details>
<summary><strong>What each password protects · Auto-lock and Touch ID</strong></summary>

- **One note.** Click the lock in the note editor to set a password. It protects the title, text, tags and attachments. The node's position, folder, manual links, shape, icon and color remain visible. While the note is locked, a pattern of dots hides its title on the map, in the sidebar and in tabs. Unlock it to see the title you set in the editor. Workspace search excludes the note even while you have it open.
- **Local library.** In **Settings → Space protection**, choose **Set library password** to protect the spaces stored together on this computer. Spaces in separate folders have their own passwords.
- **One space.** Choose **Encrypt space** at creation or **Settings → Space protection → Encrypt space…** later. Videron encrypts the map, notes, attachments and full revision history locally and on the connected server. It also encrypts this project in earlier server backups and any configured [maintenance archives](docs/server-setup.md#managed-backups). External copies stay unchanged.

Videron uses AES-256-GCM with a key derived from your password using Argon2id. Unlock the space to search its contents locally. Under **Settings → Auto-lock**, choose an idle timeout or **No idle timer**. Locking Windows also locks open protected content after saving your edits. [Encryption guide](docs/guide.md#encryption)

On a Mac with Touch ID, select **Use Touch ID on this Mac** when unlocking a protected note, space or library with its password. The Secure Enclave protects the saved unlock key on that Mac. [Set up Touch ID](docs/guide.md#touch-id-on-macos)

You can also opt into [saved access on macOS](docs/guide.md#saved-access-on-macos) for individual items. Anyone using your unlocked Mac account can open those items in Videron.

</details>

<details>
<summary><strong>Check the negotiated key exchange</strong></summary>

### Post-quantum protection for sync

Videron Sync supports **hybrid post-quantum key exchange** in TLS 1.3. When both ends negotiate `X25519MLKEM768`, they combine X25519 with ML-KEM-768 to establish the session keys that protect notes in transit. The client verifies the sync server's pinned ECDSA certificate, including when connecting through Cloudflare Tunnel. [ML-KEM standard (FIPS 203)](https://csrc.nist.gov/pubs/fips/203/final)

Click the connection status at the bottom of the sidebar to see the negotiated group. Turn on **Require for this server** to stop sync before credentials or notes are sent if a post-quantum exchange cannot be established. This setting applies to that server's projects on this computer. [Connection details](docs/server-setup.md#connect-two-computers)

</details>

## Sync across computers

Use a folder managed by your cloud drive or host [Videron Sync](docs/server-setup.md). Different notes merge automatically after offline edits. If two people edit the same note, you can compare both versions before choosing which to keep.

The server password grants access to all projects on that server. The server can read ordinary notes in unencrypted spaces. For an encrypted project, enter the separate space password on each computer to protect its local copy and resume sync. Project names, file sizes and upload times remain visible to the server.

<details>
<summary><strong>Connect two computers, manage devices and restore backups</strong></summary>

- **Your own server.** In the space switcher, choose **Connect to server…** and enter its address and server password. Connect your current space, then select **Open project** for the same project on the second computer. Videron creates a working copy automatically. **Saved to server** confirms delivery. Click the sidebar status for connection details.
- **A cloud-synced folder.** Create a space in a folder managed by your cloud drive. Sync the entire folder, including the hidden `.videron-sync` directory. On the second computer, choose **Open from folder…** in the space switcher.

Open **Sync settings… → Server devices…** to see recent access and revoke a device’s access to all projects. Its local copies remain on that device. [Manage devices](docs/server-setup.md#manage-devices)

Under **Settings → Space protection → Server backups…**, you can [restore a backup](docs/guide.md#server-backups) as a separate local space with sync off. The server keeps the latest **3** automatic and manual backups per project by default. You can set the limit from **1 to 30**.

</details>

<details>
<summary><strong>Host Videron Sync on your own machine</strong></summary>

## Run your own sync server

Download Videron Sync for the computer that will host your projects. On Linux with systemd, unpack the server archive and run `sudo ./install.sh sync.example.net`, replacing the example domain with your address. The installer asks for a server password and starts the service. On Windows and macOS, you can run the server from a terminal. [Server setup, backups, and updates](docs/server-setup.md)

</details>

## Build the desktop app

<details>
<summary><strong>Requirements and build commands</strong></summary>

To build from source, install Go 1.26.11 or later. Windows needs the Microsoft Edge WebView2 Runtime. On macOS, install the Xcode Command Line Tools with `xcode-select --install` if you don't already have them. The macOS and Linux build steps use CMake to build the bundled voice recognizer.

Run the following command from the directory containing `go.mod`. Go downloads Wails and its dependencies on the first build. The frontend, fonts, and icons are included in the repository.

```sh
go run github.com/wailsapp/wails/v2/cmd/wails@v2.17.1 build -s -skipbindings -trimpath
```

On Ubuntu 24.04, build against WebKitGTK 4.1 with these commands.

```sh
sudo apt install build-essential cmake pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev
go run -tags webkit2_41 github.com/wailsapp/wails/v2/cmd/wails@v2.17.1 build -tags webkit2_41 -s -skipbindings -trimpath
```

| System | Launch the app |
| --- | --- |
| Windows · PowerShell | `.\build\bin\Videron.exe` |
| macOS · Terminal | `open build/bin/Videron.app` |
| Linux · Terminal | `./build/bin/Videron` |

Keep one local desktop build at the path shown above. Close the running app before rebuilding and use the same filename each time. Stage release packages and checksums in a separate directory.

</details>

<details>
<summary><strong>Source layout and packages</strong></summary>

### Source layout

| Location | What lives there |
| --- | --- |
| Repository root | Desktop entry point and Wails bindings |
| [frontend](frontend/) | Note editors, map and other desktop UI |
| [internal/client](internal/client/) | Desktop application workflows, session lifecycle and integration tests |
| [internal/acp](internal/acp/) | ACP client protocol, agent process lifecycle and one-time permissions |
| [internal/agentmcp](internal/agentmcp/) | Local MCP transport, saved agent pairings and per-note access |
| [internal/desktop](internal/desktop/) | Window placement, session-lock notifications, native folder picker and file manager integration |
| [internal/foldersession](internal/foldersession/) | Open and suspended folder workspace sessions and key lifetimes |
| [internal/localprotect](internal/localprotect/) | Device-local credential protection shared by MCP pairing and sync profiles |
| [internal/vault](internal/vault/) | Storage encryption, protected note validation and compatibility tests for the v1 file format |
| [internal/workspacestore](internal/workspacestore/) | Local workspace catalog, folder workspace files, revision history and compatibility tests |
| [internal/library](internal/library/) | Personal library loading, autosave, encryption lifecycle and compatibility tests |
| [internal/workspacemerge](internal/workspacemerge/) | Three-way workspace merge, conflict choices and their unit tests |
| [internal/notesession](internal/notesession/) | Note unlock lifetimes and in-memory editor undo history |
| [internal/syncclient](internal/syncclient/) | Client authentication, project selection, change notifications and transfer of missing records |
| [internal/syncworkspace](internal/syncworkspace/) | Server projects, connection tickets, working copy enrollment and background synchronization |
| [cmd/videron-sync](cmd/videron-sync/) | Sync server entry point |
| [internal/syncserver](internal/syncserver/) | Sync server implementation and tests |

</details>

---

<p align="center">
  <a href="docs/README.md">Documentation</a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="https://github.com/JordexDef/Videron/releases">Release history</a> ·
  <a href="https://github.com/JordexDef/Videron/issues">Report an issue</a> ·
  <a href="README.ru.md">Русский</a>
</p>
