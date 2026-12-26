import type { Device, Iface, Monitor, NetworkState, Settings } from "@/lib/types";
import { DEFAULT_OPTIONS } from "@/lib/monitors";

export const device = (id: string, over: Partial<Device> = {}, ip: string | null = null): Device => ({
  id, networkId: "n", name: id, hostname: null, mac: null, macRandomized: false, vendor: null, model: null, category: "unknown", categoryCertainty: "unknown", categoryEvidence: "", os: null, osCertainty: "unknown",
  icon: null, groupId: null, recognized: true, favorite: false, archived: false, manual: false, isSelf: false, isGateway: false, notes: "", notify: "default", webUrl: null, sshPort: null, status: "online",
  firstSeen: 1, lastSeen: 2, iface: null, sources: ["arp"], tags: [], addresses: ip ? [{ ip, current: true, firstSeen: 1, lastSeen: 2 }] : [], services: [], avgLatencyMs: null, lastLatencyMs: null, ...over,
});

export const settings = {
  onboarded: true, theme: "dark", preferredInterface: "", autoDiscovery: false, discoveryIntervalMins: 10, monitorIntervalSecs: 60, monitorTimeoutMs: 3000, monitorFailThreshold: 3, monitorRetries: 1,
  bandwidthIntervalSecs: 2, bandwidthUnit: "bits", internetCheck: false, internetIntervalSecs: 30, internetEndpoints: ["1.1.1.1:443"], dnsCheckName: "example.com", certWarnDays: 14, dashboard: [],
} as unknown as Settings;

export const iface: Iface = { index: 1, name: "en0", label: "Wi-Fi", kind: "wifi", mac: null, macHidden: false, ipv4: [{ ip: "10.0.0.2", prefix: 24, netmask: "255.255.255.0" }], ipv6: [], up: true, isDefault: true, gateway: "10.0.0.1", gatewayV6: null, gatewayMac: null, dns: [], speedBps: null, mtu: null, discoverable: true };
export const net: NetworkState = { interfaces: [iface], active: iface, network: { id: "n", name: "Home", gatewayIp: "10.0.0.1", gatewayMac: null, cidr: "10.0.0.0/24", lastSeen: 1 }, ranges: [], suggested: "10.0.0.0/24", discovering: false };

export const monitor = (over: Partial<Monitor> = {}): Monitor => ({
  id: "m", name: "Web", kind: "tcp", target: "10.0.0.5", port: 80, deviceId: null, enabled: true, intervalSecs: 60, timeoutMs: 1000, retries: 0, failThreshold: 1, options: DEFAULT_OPTIONS, networkId: null,
  status: "up", statusSince: null, failures: 0, lastCheck: null, lastOk: null, lastMs: null, lastDetail: "", certExpires: null, uptime24h: null, uptime30d: null, ...over,
});
