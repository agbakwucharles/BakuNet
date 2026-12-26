# Installation

BakuNet has no published downloads yet. `yarn tauri build` creates an installer for the system it runs on, in `target/release/bundle`.

| System | Formats | Needs |
| --- | --- | --- |
| macOS 12 or later, Apple silicon or Intel | `.dmg` | Nothing else |
| Linux x86-64 with glibc 2.35 or later | `.AppImage`, `.deb`, `.rpm` | WebKitGTK 4.1, `iproute2`, and a Secret Service provider such as GNOME Keyring or KWallet for integration credentials |
| Windows 10 or later, x86-64 | NSIS `.exe` | WebView2, which the installer adds if it is missing |

Only the Apple silicon build has been run so far. See [STATUS.md](STATUS.md).

## Permissions

BakuNet runs as a normal user. Do not run it as root or administrator.

### macOS

- **Local network.** macOS asks the first time BakuNet looks for devices. Without this permission scans find nothing. Change it later in System Settings → Privacy & Security → Local Network.
- **Notifications.** Asked for on first use.
- **MAC addresses** are hidden by macOS 27. See [Network capabilities](NETWORK_CAPABILITIES.md#mac-addresses-on-macos).

### Linux

- **Ping** uses unprivileged ICMP sockets. Most distributions allow them. If BakuNet reports that ping is unavailable, an administrator can allow it:

  ```sh
  echo 'net.ipv4.ping_group_range = 0 2147483647' | sudo tee /etc/sysctl.d/99-ping.conf
  sudo sysctl --system
  ```

  Without it, discovery and monitoring fall back to TCP, and ping and traceroute are unavailable.
- **Firewall.** Allow incoming UDP 5353 (mDNS) if devices do not show their names.

### Windows

- Windows Firewall may ask about network access. Allow **private networks** so BakuNet can receive mDNS and SSDP replies.

## Signing

Builds are not signed or notarized unless you supply certificates.

- **macOS** blocks an unsigned download. After you have checked the file's checksum, open it from System Settings → Privacy & Security → Open Anyway. To sign, set the [Tauri signing variables](https://v2.tauri.app/distribute/sign/macos/) before building.
- **Windows** SmartScreen warns about unsigned installers. See [Tauri's Windows signing guide](https://v2.tauri.app/distribute/sign/windows/).

## Your data

| System | Folder |
| --- | --- |
| macOS | `~/Library/Application Support/app.techwithbaku.bakunet` |
| Linux | `~/.local/share/app.techwithbaku.bakunet` |
| Windows | `%APPDATA%\app.techwithbaku.bakunet` |

It holds the SQLite database and the `logs` folder. To uninstall completely, delete the integrations inside BakuNet first, which removes their stored credentials, then remove the app and this folder.
