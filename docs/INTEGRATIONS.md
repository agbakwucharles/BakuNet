# Integrations

Integrations read information from a router or switch that you administer. They never change its configuration. BakuNet works without them.

## SNMP

Works with most managed switches, routers and access points.

| Read | Source |
| --- | --- |
| Name, description, uptime | SNMPv2-MIB |
| Interfaces, speed and traffic | IF-MIB, with 64-bit counters where available |
| Addresses and MAC addresses | IP-MIB ARP table |
| Verified links | LLDP-MIB |
| Which MAC address is on which port | BRIDGE-MIB |

Use **SNMPv3 with authentication and encryption** and a read-only user. SNMPv2c sends its community string unencrypted. Anything the device does not offer is listed as not available.

## OpenWrt

Uses the router's `ubus` JSON-RPC interface, which needs the `rpcd` and `uhttpd-mod-ubus` packages. BakuNet reads board information, interfaces and traffic, DHCP leases and wireless clients. A user limited to read access is enough. Use HTTPS. If the router has a self-signed certificate, accept it explicitly for that router.

## Write a new integration

1. Add a module in `src-tauri/src/integrations` and implement `Adapter`. It has one method, `fetch`, which returns a `Snapshot`.
2. Put optional features that fail into `Snapshot::unavailable`, in words a user understands. Return an error only when the device cannot be read at all.
3. Add it to `build` in `integrations/mod.rs`, and to the `KINDS` list and form in `src/pages/Integrations.tsx`.
4. Test it against recorded responses with secrets removed. See the tests in `openwrt.rs`.

An adapter must only read, must not try other credentials, and must not write secrets into errors.

## BakuSSH (planned)

BakuSSH is a separate project by TechWithBaku. The two do not depend on each other, and nothing connects them today.

**Open SSH in a terminal** hands the address to the system's terminal. All of it goes through one function, `launch::ssh(user, ip, port)`. A BakuSSH integration would add a launch target there, subject to these rules:

- Only the address, port and user name are passed on. Passwords, keys and monitoring data never are.
- The user chooses the target in Settings, and the terminal stays the default.
- If BakuSSH is not installed, BakuNet says so and offers the terminal.
