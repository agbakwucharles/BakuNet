# Status

Version 0.1.0, unreleased. Last checked on 25 December 2026.

"Verified" below means that it was run and the result was checked. Everything else is listed as not verified, even where the code exists.

## Implemented

| Area | What works |
| --- | --- |
| Discovery | Full and quick scans of confirmed ranges, cancel, automatic scans (off by default), ICMP, neighbor table, TCP fallback, mDNS, SSDP, local reverse DNS |
| Devices | Classification with evidence, groups, tags, notes, icons, favorites, merge, archive, manual entry, history |
| Map | Automatic layout, saved positions, collapsible groups, search highlighting, documented links, PNG export |
| Monitoring | Ping, TCP, HTTP(S) and DNS checks, retries, outages, uptime, certificate expiry |
| Bandwidth | Live and historical traffic of this computer's adapters, and of router or switch ports |
| Diagnostics | Ping, traceroute, DNS lookup, TCP test, port check, internet check, sleep and network change handling |
| Integrations | Read-only SNMP v2c and v3, OpenWrt |
| Events and reports | Event history, system notifications, quiet hours, HTML, JSON and CSV export |
| Data | Backup, restore, configuration import and export, retention limits |
| Interface | Dark, light and system themes, resizable panels, configurable dashboard, command palette, keyboard shortcuts |

## Verified

On macOS 27 with Apple silicon:

- 93 Rust tests and 20 interface tests, plus a test of SNMP v2c and v3 against a real `snmpd` on loopback.
- Nine end-to-end scenarios that drive the real interface against the real backend in Chromium, under the app's own content security policy.
- The packaged app starts, and every page renders in the system webview.
- Discovery on a real network, limited to the gateway and the computer itself.
- On Ubuntu 24.04 (ARM), the backend found all nine devices of an isolated container network, and the dashboard, map, inventory, monitoring and ping worked. The interface ran in a browser, not in the app window.
- Speed with 400 devices, 100 monitors and 2 million stored checks: device and monitor queries took 15 ms or less and pages opened in under a second.

CI builds the code and runs the Rust tests on Linux, macOS and Windows, and the end-to-end scenarios on Linux.

## Not verified

- **Linux and Windows installers.** They have not been built, and nobody has used the app window on either system.
- **macOS on Intel.** Not built.
- **A full scan of a real network.** Not run, because the person who administers the network has to confirm the range.
- **Real routers and switches.** OpenWrt was tested against recorded responses only, and SNMP only against `snmpd`.
- **System dialogs.** Choosing files for export, backup, restore and import was not tested by hand. The code behind them has tests.
- **System notifications, and storing credentials in the system's credential manager from the app.**
- **The release workflow.** Written, but never run. The CI workflow runs on every push.

## Known limitations

- MAC addresses and manufacturers are not available on macOS 27 without Apple's entitlement. See [Network capabilities](NETWORK_CAPABILITIES.md#mac-addresses-on-macos).
- Traffic of other devices needs a router or switch integration.
- Monitoring stops when the app is closed.
- Address sweeps cover IPv4 only.
- The database is not encrypted.
- Installers are not signed or notarized.
- There is no automatic update.

## Remaining work

1. Run the app and the installers on Linux, Windows and Intel Macs.
2. Test the system features listed above by hand on each system.
3. Collect compatibility reports for real SNMP and OpenWrt devices.
4. Sign and notarize releases, and request the macOS entitlement.
5. Consider a background service, more integrations, and the BakuSSH launch target described in [Integrations](INTEGRATIONS.md#bakussh-planned).
