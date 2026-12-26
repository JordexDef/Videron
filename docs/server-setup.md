# Host your own Videron Sync server

**English** · [Русский](server-setup.ru.md)

Videron Sync 0.46 and later can host several projects on one server. The **server password** grants access to the project catalog and sync for all projects. The **space password** lets the client decrypt one project. The server can see project names, file sizes and upload times even for encrypted spaces.

To keep contents private from the first upload, select **Encrypt space** before syncing. For an existing project, update the server and clients, then choose **Settings → Space protection → Encrypt space…** on one connected computer. The client encrypts the map, notes, attachments and full history before replacing the data in the same server project. This includes revisions saved before a note got its own password.

Encryption includes earlier automatic and manual server backups. To include [maintenance archives](#managed-backups), register their directory before enabling encryption. After confirmation, check **Connection details → Server data**. On each other computer, choose **Sync settings… → Enter space password…** to encrypt its working copy and resume sync. [Space encryption and offline edits](guide.md#encryption)

## Batched history transfers

During checkout and synchronization, compatible clients transfer up to 128 history files in one request. A packet including record framing is limited to 4 MiB. Larger files travel individually. Objects arrive before revision manifests. Existing records stay immutable. After interruption the client checks the index for missing records again.

Both the server and the client must support batches. Older versions continue to use individual file transfers. If a reverse proxy sits in front of the service, allow POST and PUT on `/v1/batch` and `/v1/projects/{id}/batch` and forward the Videron headers. Direct connections and the built-in tunnel need no extra configuration.

Updating the server leaves project history and backup retention unchanged. Before updating, stop the service and copy the data directory and any external backup archives. Keep the existing startup options and data path.

## Automatic 64-version retention

Back up the stopped service's data directory and external archives. Upgrade all clients before the first sync. A compatible client with project administration rights automatically retains the latest 64 versions and the objects they need once the history has a single tip. Unresolved branches defer trimming. Offline devices need their original working folders to merge edits. Keep the `.videron-window.json` ancestry journal with snapshots. After the first cut only updated clients can write to the project. Enable workspace encryption before the first cut if needed. Enabling encryption in place after trimming is currently unavailable. Already encrypted projects support trimming.

For reverse proxies allow GET and POST on `window`, and GET and PUT on `delta`, under both `/v1/` and `/v1/projects/{id}/`. Forward Videron and HTTP precondition headers. Plain projects can transfer changed ranges of a manifest. Fully encrypted workspaces transfer intact sealed manifests.

## Review synchronized files

An authorized client can request file metadata through the existing project index. Forward the query string on `GET /v1/index?audit=1&limit=2048` and `GET /v1/projects/{id}/index?audit=1&limit=2048`, including `snapshot` and `offset` on later pages. Preserve the `X-Videron-Audit` response header. If the inventory changes between pages, the server returns HTTP 409. Refresh the list to start again.

The inventory includes the bootstrap file, revisions and data objects for the selected project. Sizes reflect the files as stored, including encryption overhead. Rolling backups, maintenance archives and local drafts are separate. Access follows the permissions of the current server connection. Several devices using the same server account may see the same projects.

## Install on Linux

Use a Linux VPS or a home virtual machine running systemd, such as Debian or Ubuntu Server. Run `uname -m` to check its architecture. Download the matching archive and extract it on the server, then change to the directory containing `install.sh` and `videron-sync`. [Linux x86_64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-linux-amd64.tar.gz) · [Linux aarch64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-linux-arm64.tar.gz)

Pass the address your computers will use to reach the server. Replace the example domain with your own domain or public IP address.

```sh
sudo ./install.sh sync.example.net
```

On the first installation, enter and confirm a server password in the terminal. The `videron-sync` service starts at boot under a dedicated user account and listens on **TCP port 8743**. Give the address and password to the people who need access. After verification, Videron remembers the server identity and stores the credentials for subsequent syncs.

**On a VPS**, use its public IP address or a domain that resolves to that address. Allow incoming traffic on **TCP port 8743** in both the provider's firewall and the active Linux firewall. For UFW, run `sudo ufw allow 8743/tcp`.

## Run on Windows or macOS

**Windows.** Download the server EXE for your processor. Rename it to `videron-sync.exe` and open PowerShell in that folder. [Windows x64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-windows-amd64.exe) · [Windows ARM64](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-windows-arm64.exe)

```powershell
.\videron-sync.exe -set-password
.\videron-sync.exe -public sync.example.net
```

**macOS.** Extract the server archive and open Terminal in the folder containing `videron-sync`. The same download works on Apple silicon and Intel. [Download for macOS](https://github.com/JordexDef/Videron/releases/download/v0.56.2/Videron-Sync-0.56.2-macOS-universal.tar.gz)

```sh
./videron-sync -set-password
./videron-sync -public sync.example.net
```

Run the first command once to set the server password. For each start, run the second command with your own domain or IP address. The server listens on TCP port 8743 while the terminal is open. Press Ctrl+C to stop it. Its default data folder is `%AppData%\VideronSync` on Windows and `~/Library/Application Support/VideronSync` on macOS.

## Choose what a browser displays

Since Videron Sync 0.36, visitors to `/` see an interactive landing page by default. To return **404** instead, select `off` during installation. Videron can sync in either mode.

```sh
sudo ./install.sh --landing=off sync.example.net
```

To change an existing installation, run `sudo ./install.sh --landing=off` from the extracted archive. To restore the landing page, run `sudo ./install.sh --landing=interactive`. The installer restarts the service and remembers the setting for future upgrades.

You can also configure this through `sudo systemctl edit videron-sync`. Under `[Service]`, add `Environment=VIDERON_LANDING=off` or `Environment=VIDERON_LANDING=interactive`, then run `sudo systemctl restart videron-sync`. This setting overrides the installer's choice. When running the server manually, use the `VIDERON_LANDING` environment variable or the `-landing=off` or `-landing=interactive` flag. The flag takes precedence over the variable.

## Connect from home through OpenWrt

1. Bridge the VM's network adapter to your home network. In OpenWrt's DHCP settings, assign an unused LAN address, such as `192.168.1.50`, to the VM's MAC address. In LuCI 24.10, open **Network → DHCP and DNS → Static Leases**. Renew the DHCP lease and run `ip -br address` inside the VM to verify the address.
2. For direct inbound connections, you need a reachable public address. For a changing public IPv4 address, install the `luci-app-ddns` package in OpenWrt. Under **Services → Dynamic DNS**, choose your provider, enter your domain and credentials, and enable updates for the **A** record. Give the installer that domain name. For a static public IPv4 address, you can enter the IP address directly. [OpenWrt DDNS guide](https://openwrt.org/docs/guide-user/services/ddns/client)
3. Under **Network → Firewall → Port Forwards**, add a **TCP** rule from external zone **wan**, port **8743**, to zone **lan**, the VM's LAN address (for example, **192.168.1.50**), and port **8743**. Select **Save & Apply** and allow the same port in the VM's firewall. [OpenWrt firewall configuration](https://openwrt.org/docs/guide-user/firewall/firewall_configuration)
4. Test from a different network, for example by connecting a laptop to a mobile hotspot. In Videron, open **Connect to server…**, enter the domain and server password, and select **Sign in to server**.

If that check fails, compare OpenWrt's WAN IPv4 address with the connection's public IPv4 address. A WAN address in `100.64.0.0/10` often indicates carrier-grade NAT (CGNAT). Another home router may also assign a private address to OpenWrt. If you control both routers, forward the port on both or put the upstream router into bridge mode. With ISP-managed CGNAT, request a public address from the provider, host the service on a VPS, or connect your home server through a tunnel. DDNS keeps the DNS record current. Your provider's network determines whether inbound connections can reach your router. [Tunnel setup](#connect-from-home-through-cloudflare-tunnel) · [Shared address space for CGNAT, RFC 6598](https://www.rfc-editor.org/rfc/rfc6598)

## Connect from home through Cloudflare Tunnel

A tunnel works with a private address from your ISP. Run the `cloudflared` connector on the Videron Sync host. Add a public hostname such as `sync.example.net` to the tunnel, choose **TCP**, and point it to `tcp://127.0.0.1:8743`. If the connector runs on another computer, enter the server's LAN address and allow connections from the connector. For a locally managed tunnel, create the DNS route with `cloudflared tunnel route dns TUNNEL_NAME sync.example.net`. [Create a locally managed tunnel](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/do-more-with-tunnels/local-management/create-local-tunnel/)

On each client computer, open Videron and enter the public hostname and server password. Videron reaches the tunnel over HTTPS/WebSocket on port 443 and verifies the Videron Sync certificate inside the connection. This mode supports a TCP route protected by the Videron password. An interactive Cloudflare Access login in front of the tunnel requires a separate client. [Cloudflare Tunnel service types](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/routing-to-tunnel/protocols/)

### Use the same hostname in a browser

To serve web traffic and Videron clients from the same address, point the tunnel to the local HTTP listener. Run `cloudflared` on the Videron Sync host, then use `sudo systemctl edit videron-sync` to add the following listener setting. Both landing page modes use it.

```ini
[Service]
Environment=VIDERON_WEB_LISTEN=127.0.0.1:8744
```

Run `sudo systemctl restart videron-sync`, then check the response with `curl -I http://127.0.0.1:8744/`. Expect **200** in `interactive` mode and **404** in `off` mode. When launching manually, set the same address with `-web-listen=127.0.0.1:8744`.

For the sync hostname, choose the **HTTP** service and set the destination to `http://127.0.0.1:8744`. For a locally managed tunnel, update the hostname's `service` field in the YAML configuration and restart the connector. Port 8744 listens on the loopback interface. Videron opens a WebSocket to the same public hostname and verifies the server certificate inside it.

## Connect two computers

1. On the first computer, open the space containing your notes. Select **Connect to server…** from the space menu and enter the server address and password. Use `hostname:port` for a custom port. Choose **Connect this space** for an empty server project. If the server already holds notes, choose **Connect this space… → Create and connect** to publish your space as a separate project.
2. On the second computer, select the same project and open it from the server. Videron creates a working copy in the app's data directory or offers to open an existing copy. You can also choose your own folder. For an encrypted project, enter the space password.
3. Edit a different note on each computer. After syncing, both changes appear in the space. If versions of the same note conflict, select the copy to keep and confirm the choice. **Decide later** keeps the decision pending. To sync manually, use **Sync settings… → Sync now**.

The sidebar shows the server name and sync status for the current space. **Saved to server** confirms that the server received the saved changes. Click the status for the connection type, working folder and time of the last successful sync, or to retry after an interruption.

**Post-quantum key exchange** shows the key exchange and TLS version negotiated with Videron Sync, including through a Cloudflare Tunnel. Select **Require for this server** to apply the requirement to its projects on this computer. If a connection cannot negotiate a post-quantum exchange, sync stops and local edits stay on the device.

To move the working copy, open **Sync settings… → Projects and folder…** and select a new empty folder. You can move the current working copy with its history and server connection. To start a separate collection of notes, create a new project and give it a name. The original project stays in the server's project list.

## Manage devices

Open a connected space and choose **Sync settings… → Server devices…**. If prompted, sign in with the **server password** to register this computer and upgrade its older connections. The list shows computer names, last access when known and **This computer**. These details are visible to the server. It stores a hash of each new device token.

Choose **Revoke… → Revoke access** beside another device to stop that connection from syncing all projects. Its downloaded files stay on the device. **Older connections and codes** groups shared credentials that cannot be distinguished by computer. Revoking this row invalidates all existing pairing codes and older shared logins together.

Anyone who knows the server password can sign in again. If it may have been exposed, [change the server password](#upgrade-and-back-up). This invalidates all existing connections. Space passwords stay the same.

## Maintain the server

### Rename or remove a project

With both client and server running version 0.47 or later, open **Sync settings… → Projects and folder…**, select a project, and click **Rename**. Connected computers see the new name on their next sync. They keep their working folders and the password for an encrypted space.

**Delete from server…** asks you to confirm the project by name. It removes the project's notes, history and all automatic and manual backups from the server for everyone. Maintenance archives remain in their separate directory. Computers that downloaded the project keep their local copies. On their next connection, those copies stop syncing and retain edits made offline. Anyone with access to the server's project list can manage its projects.

To remove a space from one computer's list, open the space switcher and choose **Spaces on this computer… → Remove from list**. By default, the files stay in their folder. For the active space, you can also choose to delete its working copy from disk.

### Automatic and manual backups

The server stores project snapshots in the `rolling/` subdirectory of its data directory. No extra configuration is needed. The first check runs about two minutes after startup, then every 15 minutes. A project with data gets an initial backup. The next automatic backup requires changes and at least 24 hours since the last backup, including one created manually.

Open **Settings → Space protection → Server backups…** in the desktop app. **Backups to keep** defaults to **3** per project and accepts **1–30**, counting both kinds together. A new backup replaces the oldest once the limit is reached. The app asks for confirmation if reducing the limit or creating a manual backup will delete existing backups.

Use [**Restore… → Create and open**](guide.md#server-backups) to recover a project as a separate local space with its history and, if encrypted, the same space password. The copy opens with sync disabled. The current project stays intact.

**Keep an independent copy on another disk.** A drive failure can destroy the live data and all backups on that drive. Each snapshot contains a full copy of the project and its history. Allow room for one more copy during rotation because the server verifies the new one before removing the oldest.

### Upgrade and back up

To upgrade, unpack the new archive and run `sudo ./install.sh` again. The installer keeps the existing public address, server key, and space data in `/var/lib/videron-sync`. To change the public address, pass the new domain or IP address to the installer.

These commands show the service status and its latest log messages.

```sh
systemctl status videron-sync
sudo journalctl -u videron-sync -n 30
```

To change the server password, run `sudo ./install.sh --change-password` from the extracted archive. Sign in again on each trusted device. When you first enable a password on an older server, its existing connections retain access. For a legacy client, you can display the current pairing code in a private terminal.

```sh
sudo -u videron-sync /usr/local/bin/videron-sync -pair -public sync.example.net -data /var/lib/videron-sync
```

To back up the entire server, stop the service with `sudo systemctl stop videron-sync`, copy the entire `/var/lib/videron-sync` directory with its permissions intact, and restart it with `sudo systemctl start videron-sync`. Keep the backup private. Its `identity.json` includes the server’s private key, pairing secret and device registry. Restoring an older backup can restore revoked access and unencrypted revisions. Review both before reconnecting clients.

After restoring on Linux, verify that the service account owns the data directory (mode `0700`) and `identity.json` (mode `0600`). The updated server refuses to load an identity file accessible to the group or other users. Keep the original identity so existing clients can verify the same certificate. Direct sync and the inner connection through a tunnel require TLS 1.3 on this build.

### Managed backups

Administrators can register snapshots they make separately. Matching copies appear under **Maintenance archives** in the [server backup list](guide.md#server-backups). These copies are outside the project limit. The administrator decides how long to keep them.

Before encrypting an existing project, update the server and client to builds supporting space protection protocol v2. Start the server with `-backup-root DIR` or set `VIDERON_BACKUP_ROOT` in the service environment and restart it. Use a private directory separate from live data, writable by the service account. This option registers existing archives and leaves the automatic backup schedule unchanged.

Keep one snapshot per subdirectory of `DIR`. Use `NAME/space` for the default project and `NAME/projects/<id>` for named projects. Snapshots with an extra `state/` level, such as `NAME/state/space`, are also supported. Keep unrelated files out of the root. **Do not add or change snapshots during encryption.**

When you encrypt a space, Videron Sync checks both the project directory and its history identifier. It checks automatic and manual backups, registered maintenance archives and any earlier backups in their `rolling/` directories. In each match it verifies an encrypted `project.vdb` before removing the original project files. Other projects and `identity.json` are unchanged. Unregistered third-party archives, exports and backups on disconnected servers need separate protection.

The client derives a separate recovery key pair from the space key and sends only the public key. Each archive uses a fresh AES-256-GCM key wrapped with HPKE (ML-KEM-768 and X25519). The archive includes the space salt so you can restore it offline with the **space password**.

For an offline recovery of a `project.vdb` archive, run the following command in a terminal on a trusted computer. Enter the space password at the hidden prompt. Choose a new output directory outside live data.

```sh
videron-sync -restore-backup NAME/space/project.vdb -out restored-project
```

The output contains the original files of that project only, in plaintext. Keep the original checksum manifests private and use them to verify the restored files. Protect the restored directory before bringing it online.
