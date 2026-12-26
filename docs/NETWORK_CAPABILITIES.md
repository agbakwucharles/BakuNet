# Network capabilities

What BakuNet can find out, how, and where the system or the network sets the limit. It uses ordinary traffic and normal user rights throughout.

## Discovery

A **full scan** checks every address in the authorized ranges. A **quick scan** checks only devices that are already known or in the system's neighbor table. By default, one in six automatic scans is a full one.

| Method | What it adds | Limits |
| --- | --- | --- |
| ICMP echo (ping) | Presence, response time | Many devices ignore it, and phones sleep |
| Neighbor table (ARP, NDP) | Devices that ignore ping, MAC addresses | Same network segment only. Hidden on macOS 27. |
| TCP connection to a few common ports | Presence when ping is ignored | A device with a strict firewall stays invisible |
| mDNS / Bonjour | Names, models, advertised services | Only what the device announces |
| SSDP / UPnP | Names and models of TVs, media players and routers | Only what the device announces |
| Reverse DNS | Host names | Only asks DNS servers on your own network, so private addresses never leave it |
| Router integration | DHCP leases, wireless clients, MAC addresses | Needs credentials |

A device goes from *Online* to *Not answering* after one missed scan, and to *Offline* after three. A sleeping phone therefore does not cause an alert at once.

A device that uses a new private MAC address looks like a new device. If BakuNet lists one twice, use **Merge into another device**.

### What limits a scan

- A range has to be confirmed by the user and can hold up to 4,096 addresses (a `/20`).
- Public ranges are refused unless this computer has an address in them.
- 32 addresses are checked at once by default, and at most 128.
- Ranges belong to one network. On a different network, nothing is scanned until you authorize a range there.

## How certain is it?

| Label | Meaning | Example |
| --- | --- | --- |
| Confirmed | Known for certain, or set by you | The default route points to this address, so it is the gateway |
| Reported by the device | The device says so itself | An mDNS model name |
| Inferred | Concluded from hints. Hover over it to see them. | A printer service suggests a printer |
| Not identified | Nothing to go on | |

## MAC addresses on macOS

Since macOS 27, the system hides hardware addresses from apps, including those of other devices and of this Mac's own adapters. BakuNet detects this and says so. It does not try to get around it.

As a result, on macOS 27:

- MAC addresses and manufacturers are not available.
- Devices are recognized by their announced name and their IP address. If a device without a name changes its address, it can appear as a new device.
- Networks are recognized by gateway address and range. Two networks with the same gateway address and range look the same.

There are two ways to get them back:

1. **Connect your router.** An SNMP or OpenWrt integration reports MAC addresses itself.
2. **Build with Apple's entitlement.** Apple offers the *Network Topology Observation* capability, `com.apple.developer.networking.topology-observation`, to developer accounts ([Apple Developer Forums](https://developer.apple.com/forums/thread/841958)). It needs a provisioning profile and a signed build. BakuNet reads the neighbor table the same way in either case, so it should use the addresses once the system allows it. This has not been tested.

## Map links

| Link | Basis |
| --- | --- |
| Verified | A switch or router reported the neighbor over LLDP |
| Same network segment | This computer saw the device directly. The cabling is unknown. |
| Assumed segment | The address belongs to the range, but the device was not seen directly |
| Documented | You added it |

## Bandwidth

The operating system's interface counters measure **this computer's** traffic, including traffic inside the local network. On a switched or wireless network a computer cannot see what other devices send. For that, connect a router or switch and read its port counters. History covers only the time BakuNet was running.

Utilization needs a link speed. Some adapters, virtual ones in particular, do not report it.

## Diagnostics by system

| | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Ping | Unprivileged ICMP socket | Unprivileged ICMP socket, if `ping_group_range` allows it | IP Helper API |
| Traceroute | Same socket with limited TTL | Same socket, reading its error queue | IP Helper API |
| Neighbor table | `arp` and `ndp` | `ip neigh`, or `/proc/net/arp` | IP Helper API |

**Port check.** Opens ordinary TCP connections to at most 1,024 ports, at most 200 per second and 50 by default. *No answer* means the port may be open or closed. Names are the usual service for a port number, not a test of what runs there.

## Sleep and network changes

After the computer wakes or changes networks, BakuNet waits about 12 seconds before it runs checks again. Monitors for a private address only run on the network where you created them, so taking a laptop out of the house does not report your servers as down.
