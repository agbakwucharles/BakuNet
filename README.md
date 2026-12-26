<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="112" alt="BakuNet logo"></p>

<h1 align="center">BakuNet</h1>

<p align="center">A lightweight, open-source network management platform for device discovery, network visualization, bandwidth monitoring, and diagnostics.<br>Part of <strong>Baku Tools</strong> by <a href="https://www.techwithbaku.app/">TechWithBaku</a>.</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/agbakwucharles/BakuNet" alt="License: MIT"></a>
  <a href="https://github.com/agbakwucharles/BakuNet/actions/workflows/ci.yml"><img src="https://github.com/agbakwucharles/BakuNet/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="https://github.com/agbakwucharles/BakuNet/releases"><img src="https://img.shields.io/github/v/release/agbakwucharles/BakuNet?include_prereleases&label=release" alt="Latest release"></a>
  <a href="#supported-systems"><img src="https://img.shields.io/badge/tested%20on-macOS-informational" alt="Tested platform: macOS"></a>
</p>

![BakuNet dashboard with device counts, connection health, live traffic and monitored services of a demo network](docs/screenshots/dashboard.png)


BakuNet is a desktop app that finds the devices on your network, maps them, watches whether they and their services are up, and helps you work out what went wrong. It runs on macOS, Linux and Windows.

Everything stays on your computer. There is no account, no cloud service, no telemetry and no subscription. BakuNet is open source under the [MIT license](LICENSE), by TechWithBaku.

> **Status: 0.1, first release.** It has been run and tested on macOS (Apple silicon). On Linux, the backend and interface were tried, but not the installed app. On Windows, CI builds the code and runs the tests, but nobody has tried the app by hand. [docs/STATUS.md](docs/STATUS.md) lists exactly what has been verified.

## What it does

- **Discovery.** Finds devices with ping, the system's neighbor table, a light TCP check, Bonjour/mDNS and SSDP/UPnP. It only scans address ranges you have confirmed you may scan.
- **Inventory.** Names, groups, tags, notes, icons and favorites. Each guess about a device says that it is one, and what it is based on.
- **Network map.** Verified, observed, assumed and hand-documented links look different. BakuNet never draws cabling it does not know about.
- **Monitoring.** Ping, TCP, HTTP(S) and DNS checks with uptime, response times, outage history and certificate expiry.
- **Bandwidth.** Live and historical traffic of this computer, and of router or switch ports through an integration.
- **Diagnostics.** Ping, traceroute, DNS lookup, TCP test, internet check, and a port check for hosts you administer.
- **Integrations.** Read-only SNMP (v2c and v3) and OpenWrt.
- **Events, notifications and reports.** Quiet hours and per-device rules. Export to HTML, JSON or CSV.

## Screenshots

The real interface and backend, connected to an isolated network of containers, on Linux. For these pictures the interface ran in a browser through a development bridge, so they have no window frame.

**Network map with a gateway and two groups of devices**

![Network map with a gateway and two groups of devices](docs/screenshots/network-map.png)

**Device inventory with the details of one device**

![Device inventory with the details of one device](docs/screenshots/devices.png)

**Monitors with response times and availability**

![Monitors with response times and availability](docs/screenshots/monitoring.png)

**Ping results with a response time chart**

![Ping results with a response time chart](docs/screenshots/diagnostics.png)

## Supported systems

| System | State |
| --- | --- |
| macOS, Apple silicon | Run and tested |
| Linux, x86-64 | Backend and interface tried on Ubuntu 24.04, [installers not yet tested](docs/STATUS.md) |
| Windows 10 and 11, x86-64 | Set up in CI, [not yet tested](docs/STATUS.md) |

## Technology

| Part | Built with |
| --- | --- |
| Desktop shell | Tauri 2 |
| Backend | Rust, Tokio, SQLite, hickory-resolver, mdns-sd, snmp2, rustls |
| Interface | React 19, TypeScript, Tailwind CSS, Radix UI, React Flow, Recharts |
| Build and tests | Vite, Vitest, Playwright, Cargo, Yarn 1 |

## Install

There are no published downloads yet. Build it from source as described below. [docs/INSTALLATION.md](docs/INSTALLATION.md) covers installers, system requirements and permissions for each system.

## Build from source

You need [Rust](https://rustup.rs) 1.95 or later, Node.js 22 or later, Yarn 1, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```sh
yarn install
yarn tauri dev      # run in development
yarn tauri build    # build an installer for this system
```

To run the checks:

```sh
yarn lint && yarn test && yarn build
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Privacy

BakuNet contacts servers outside your network in three cases only:

| When | What it contacts | Default |
| --- | --- | --- |
| Internet connectivity checks | `1.1.1.1:443` or `9.9.9.9:443`, and `example.com` in DNS. You can change these. | Off |
| Public IP address lookup | `https://api.ipify.org`, each time you press the button. You can change this. | Off |
| Monitors and diagnostics you start | The hosts you enter | None |

Router and switch credentials are kept in the system's credential manager, never in the database, logs, reports or backups.

## Scan responsibly

Only scan networks that you own or have permission to administer. BakuNet has no exploits, credential testing or stealth scanning, and contributions that add them will be declined.

## Known limits

- **macOS 27 hides MAC addresses from apps.** BakuNet then identifies devices by name and address, and cannot show manufacturers. [Details and options](docs/NETWORK_CAPABILITIES.md#mac-addresses-on-macos).
- **A computer sees only its own traffic.** Traffic per device needs a router or switch integration.
- **Monitoring runs while the app is open.** There is no background service.
- **Discovery sweeps IPv4 only.** IPv6 devices appear when they answer locally or announce themselves.

## Architecture

Rust does all the work and holds all the state. `crates/netcore` talks to the network and knows nothing about the app. `src-tauri` adds the database, monitoring and integrations. The React interface displays the state and sends allow-listed commands. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) describes the parts.

## Roadmap

- Run the app and its installers on Linux, Windows and Intel Macs
- Collect compatibility reports for real SNMP and OpenWrt devices
- Sign and notarize releases, and request the macOS entitlement for MAC addresses
- Consider a background service, more integrations, and opening devices in BakuSSH

## Documentation

[Installation](docs/INSTALLATION.md) · [Network capabilities](docs/NETWORK_CAPABILITIES.md) · [Integrations](docs/INTEGRATIONS.md) · [Architecture](docs/ARCHITECTURE.md) · [Development](docs/DEVELOPMENT.md) · [Third-party software](docs/THIRD_PARTY.md) · [Status](docs/STATUS.md)

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains the rules and checks, and the [code of conduct](CODE_OF_CONDUCT.md) applies everywhere in the project. Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes.

## License and maintainer

BakuNet is released under the [MIT license](LICENSE). Licenses of the software it uses are listed in [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).

Maintained by Charles, [TechWithBaku](https://www.techwithbaku.app/) · [GitHub](https://github.com/agbakwucharles)
