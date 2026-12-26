import type { MonitorInput, MonitorKind, MonitorOptions, Settings } from "./types";

export interface Preset {
  id: string;
  label: string;
  kind: MonitorKind;
  port: number | null;
}
export const PRESETS: Preset[] = [
  { id: "ping", label: "Ping", kind: "icmp", port: null },
  { id: "https", label: "HTTPS website", kind: "http", port: null },
  { id: "http", label: "HTTP website", kind: "http", port: null },
  { id: "dns", label: "DNS server", kind: "dns", port: 53 },
  { id: "ssh", label: "SSH", kind: "tcp", port: 22 },
  { id: "postgresql", label: "PostgreSQL", kind: "tcp", port: 5432 },
  { id: "mysql", label: "MySQL or MariaDB", kind: "tcp", port: 3306 },
  { id: "mongodb", label: "MongoDB", kind: "tcp", port: 27017 },
  { id: "redis", label: "Redis", kind: "tcp", port: 6379 },
  { id: "docker", label: "Docker API", kind: "tcp", port: 2375 },
  { id: "smb", label: "SMB file sharing", kind: "tcp", port: 445 },
  { id: "tcp", label: "Other TCP port", kind: "tcp", port: null },
];
export const DNS_TYPES = ["A", "AAAA", "CNAME", "MX", "TXT", "NS", "PTR"];

export const DEFAULT_OPTIONS: MonitorOptions = { expectedStatus: "200-399", method: "GET", bodyContains: "", allowInvalidCert: false, dnsName: "example.com", dnsType: "A", expectClosed: false, pingCount: 3, preset: "ping" };

export function newMonitor(s: Settings, presetId: string, host = "", deviceId: string | null = null, name = ""): MonitorInput {
  const p = PRESETS.find((x) => x.id === presetId) ?? PRESETS[0]!;
  // A monitor tied to a device follows its address, so the target stays empty except for URLs.
  const target = p.kind === "http" ? (host ? `${p.id}://${host.includes(":") ? `[${host}]` : host}/` : "") : deviceId ? "" : host;
  return {
    id: null,
    name: name ? `${name} ${p.label}` : "",
    kind: p.kind,
    target,
    port: p.port,
    deviceId,
    enabled: true,
    intervalSecs: s.monitorIntervalSecs,
    timeoutMs: s.monitorTimeoutMs,
    retries: s.monitorRetries,
    failThreshold: s.monitorFailThreshold,
    options: { ...DEFAULT_OPTIONS, preset: p.id },
  };
}
