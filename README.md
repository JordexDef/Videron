# Videron

**English** · [Русский](README.ru.md) · [Documentation](docs/README.md)

Videron is a local-first desktop app for keeping notes on a map. Give two notes the same tag to link them. Zoom in to read a preview, open a folder as a smaller map, or save a route through several notes. You can write, draw and search offline.

![Videron's demo map and note tabs in a single view, with the dark theme on the left and the light theme on the right](docs/media/videron-map.png)

## Download Videron 0.56.2

The desktop app works on its own. Download Videron Sync only if you want to host a server.

| System | Desktop app | Videron Sync server |
| --- | --- | --- |
| Windows | [x64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2.exe) · [ARM64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-windows-arm64.exe) | [x64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-windows-amd64.exe) · [ARM64 EXE](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-windows-arm64.exe) |
| macOS | [DMG for Apple silicon and Intel](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-macOS.dmg) | [Archive for Apple silicon and Intel](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-macOS-universal.tar.gz) |
| Linux | [x64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-linux-amd64.tar.gz) · [ARM64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-0.56.2-linux-arm64.tar.gz) | [x64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-linux-amd64.tar.gz) · [ARM64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-linux-arm64.tar.gz) |

On Windows, run the desktop EXE. On macOS, open the DMG and drag Videron into Applications. On Linux, extract the desktop archive and run `./Videron` from that folder. The Linux builds target Ubuntu 24.04 with GTK 3 and WebKitGTK 4.1. If WebKitGTK is missing, install the runtime with `sudo apt install libwebkit2gtk-4.1-0`.

[Latest release and SHA-256 checksums](https://github.com/JordexDef/Videron/releases/latest) · [Server setup](docs/server-setup.md)

**First launch.** The app starts in Russian. Open **Настройки → Язык** (Settings → Language) and choose **English**. On the empty map, choose **Explore the demo** to try Videron in a separate space. You can install more languages in **Settings → Extensions**. [Language packs](docs/guide.md#language-packs)

## Working with notes

- **Capture a thought.** Type or dictate a quick entry directly on the map. Press **Esc** to put it aside, then choose **Drafts** on the map or in the list to resume. Drafts stay in memory, so save them before locking or quitting. [Quick notes](docs/guide.md#quick-notes)
- **Find a note in context.** Press **Ctrl+Shift+F** (**⌘⇧F** on Mac) to search the space. Press **Enter** to jump to a match or choose **Highlight on map** to see where the results are. [Search and filters](docs/guide.md#routes-charts-and-search)
- **Pick up where you left off.** Tabs remember your cursor and scroll position during the session. When titles match, tabs show the folder and, if needed, a number. Press **Ctrl+Shift+T** (**⌘⇧T** on Mac) to reopen a closed tab. [Tabs and navigation](docs/guide.md#tabs-and-navigation)
- **Organize notes.** Drag a folder window onto the tab strip. Switch between **Map** and **List** for the same folder. In the list, hold **Shift** and click to select a range, then use **Shift+↑/↓** to adjust it. [Folders and notes](docs/guide.md#folders-and-notes)
- **Write and draw.** Embed sketches, images, code blocks and tables in a text note or arrange them freely on a canvas. In a formula, drag across cells to insert a range. One undo removes the whole insertion. [Formulas and charts](docs/guide.md#formulas-and-charts)
- **Keep track of tasks.** Choose **Open tasks** in the sidebar to see unfinished checklist items and tasks linked to ideas. Select a row to jump to the original item, or choose **New checklist** to start one.
- **Work with data and scripts.** Open JSON, CSV or TSV in a data note. Sort by column, remove duplicates or select a cell and choose **Open in text** to edit the source. Run scripts with your installed Python 3. [Data notes](docs/guide.md#data-notes)
- **Move notes between apps.** Import an Obsidian vault, a ZIP archive or an Excalidraw file. Export a workspace as a Markdown folder or ZIP with its folders, relative links and images. [Import](docs/guide.md#import-notes) · [Export](docs/guide.md#export-to-markdown-or-obsidian)

**AI → Copy for AI** copies a note with its drawings and table formulas. Register a local MCP client once in **Settings → External agents**, then choose which idea it may read or manage tasks for. You can also launch an installed ACP agent from the note and track its tasks on the map. [AI agents and notes](docs/guide.md#ai-agents-and-notes)

## Encryption

- **One note.** Click the lock in the note editor to set a password. It protects the title, text, tags and attachments. The node's position, folder, manual links, shape, icon and color remain visible. While the note is locked, a pattern of dots hides its title on the map, in the sidebar and in tabs. Unlock it to see the title you set in the editor. Workspace search excludes the note even while you have it open.
- **Local library.** In **Settings → Space protection**, choose **Set library password** to protect the spaces stored together on this computer. Spaces in separate folders have their own passwords.
- **One space.** Choose **Encrypt space** at creation or **Settings → Space protection → Encrypt space…** later. Videron encrypts the map, notes, attachments and full revision history locally and on the connected server. It also encrypts this project in earlier server backups and any configured [maintenance archives](docs/server-setup.md#managed-backups). External copies stay unchanged.

Videron uses AES-256-GCM with a key derived from your password using Argon2id. Unlock the space to search its contents locally. Under **Settings → Auto-lock**, choose an idle timeout or **No idle timer**. Locking Windows also locks open protected content after saving your edits. [Encryption guide](docs/guide.md#encryption)

On a Mac with Touch ID, select **Use Touch ID on this Mac** when unlocking a protected note, space or library with its password. The Secure Enclave protects the saved unlock key on that Mac. [Set up Touch ID](docs/guide.md#touch-id-on-macos)

You can also opt into [saved access on macOS](docs/guide.md#saved-access-on-macos) for individual items. Anyone using your unlocked Mac account can open those items in Videron.

### Post-quantum protection for sync

Videron Sync supports **hybrid post-quantum key exchange** in TLS 1.3. When both ends negotiate `X25519MLKEM768`, they combine X25519 with ML-KEM-768 to establish the session keys that protect notes in transit. The client verifies the sync server's pinned ECDSA certificate, including when connecting through Cloudflare Tunnel. [ML-KEM standard (FIPS 203)](https://csrc.nist.gov/pubs/fips/203/final)

Click the connection status at the bottom of the sidebar to see the negotiated group. Turn on **Require for this server** to stop sync before credentials or notes are sent if a post-quantum exchange cannot be established. This setting applies to that server's projects on this computer. [Connection details](docs/server-setup.md#connect-two-computers)

## Sync across computers

- **Your own server.** In the space switcher, choose **Connect to server…** and enter its address and server password. Connect your current space, then select **Open project** for the same project on the second computer. Videron creates a working copy automatically. **Saved to server** confirms delivery. Click the sidebar status for connection details.
- **A cloud-synced folder.** Create a space in a folder managed by your cloud drive. Sync the entire folder, including the hidden `.videron-sync` directory. On the second computer, choose **Open from folder…** in the space switcher.

You can edit offline with either method. Videron merges changes to different notes automatically. If both computers change the same note, or one deletes a note the other edited, Videron shows both versions and lets you choose what to keep. Connected clients receive change notifications from Videron Sync and exchange missing revisions when they reconnect.

The server password grants access to all projects on that server. The server can read ordinary notes in unencrypted spaces. For an encrypted project, enter the separate space password on each computer to protect its local copy and resume sync. Project names, file sizes and upload times remain visible to the server.

Open **Sync settings… → Server devices…** to see recent access and revoke a device’s access to all projects. Its local copies remain on that device. [Manage devices](docs/server-setup.md#manage-devices)

Under **Settings → Space protection → Server backups…**, you can [restore a backup](docs/guide.md#server-backups) as a separate local space with sync off. The server keeps the latest **3** automatic and manual backups per project by default. You can set the limit from **1 to 30**.

## Build the desktop app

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

## Run your own sync server

Download Videron Sync for the computer that will host your projects. On Linux with systemd, unpack the server archive and run `sudo ./install.sh sync.example.net`, replacing the example domain with your address. The installer asks for a server password and starts the service. On Windows and macOS, you can run the server from a terminal. [Server setup, backups, and updates](docs/server-setup.md)

## User guide

The guide covers keyboard shortcuts, map routes, table formulas, encryption and the extension API. [English](docs/guide.md) · [Русский](docs/guide.ru.md)
