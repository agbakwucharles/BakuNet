import type { Certainty, Device, Iface, Monitor } from "./types";

/** Shown wherever a value was not measured, so it cannot be mistaken for zero. */
export const NONE = "n/a";

function scale(v: number, base: number, units: string[]) {
  let i = 0;
  while (v >= base && i < units.length - 1) {
    v /= base;
    i++;
  }
  return `${v >= 100 || i === 0 ? Math.round(v) : v >= 10 ? v.toFixed(1) : v.toFixed(2)} ${units[i]}`;
}

export const bytes = (v: number | null | undefined) => (v == null ? NONE : scale(v, 1000, ["B", "kB", "MB", "GB", "TB", "PB"]));

export function rate(bps: number | null | undefined, unit: "bits" | "bytes") {
  if (bps == null) return NONE;
  return unit === "bits" ? scale(bps, 1000, ["bit/s", "kbit/s", "Mbit/s", "Gbit/s", "Tbit/s"]) : scale(bps / 8, 1000, ["B/s", "kB/s", "MB/s", "GB/s", "TB/s"]);
}

export function ms(v: number | null | undefined) {
  if (v == null) return NONE;
  return v < 10 ? `${v.toFixed(1)} ms` : `${Math.round(v)} ms`;
}

export function percent(v: number | null | undefined) {
  if (v == null) return NONE;
  if (v === 100 || v === 0) return `${v}%`;
  // 99.996 must not round up to a perfect score.
  return `${Math.min(99.99, Math.floor(v * 100) / 100).toFixed(2)}%`;
}

export function duration(msec: number) {
  const s = Math.max(0, Math.floor(msec / 1000));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${s % 60}s`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
  return `${Math.floor(s / 86400)}d ${Math.floor((s % 86400) / 3600)}h`;
}

export function ago(ts: number | null | undefined, now = Date.now()) {
  if (!ts) return "never";
  const s = Math.floor((now - ts) / 1000);
  if (s < 10) return "just now";
  if (s < 60) return `${s}s ago`;
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 7 * 86400) return `${Math.floor(s / 86400)} d ago`;
  return dateTime(ts, false);
}

export function dateTime(ts: number | null | undefined, time = true) {
  if (!ts) return NONE;
  return new Date(ts).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", ...(time && { hour: "2-digit", minute: "2-digit" }) });
}

export const clock = (ts: number, seconds = false) =>
  new Date(ts).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", ...(seconds && { second: "2-digit" }) });

export function primaryIp(d: Device) {
  const cur = d.addresses.filter((a) => a.current);
  return (cur.find((a) => a.ip.includes(".")) ?? cur[0] ?? d.addresses[0])?.ip ?? null;
}

export const deviceName = (d: Device) => d.name || d.hostname || primaryIp(d) || d.mac || "Unnamed device";

export const CATEGORY_LABELS: Record<string, string> = {
  router: "Router",
  switch: "Switch",
  access_point: "Access point",
  computer: "Computer",
  server: "Server",
  mobile: "Mobile device",
  tv: "TV or media player",
  iot: "Smart home or IoT",
  vm: "Virtual machine",
  printer: "Printer",
  unknown: "Unknown",
};

export const CERTAINTY_LABELS: Record<Certainty, string> = {
  confirmed: "Confirmed",
  reported: "Reported by the device",
  inferred: "Inferred",
  unknown: "Not identified",
};

export const STATUS_LABELS: Record<Device["status"], string> = { online: "Online", uncertain: "Not answering", offline: "Offline", unknown: "Not checked" };

export const EVENT_LABELS: Record<string, string> = {
  device_new: "New device",
  device_offline: "Device offline",
  device_online: "Device back online",
  ip_changed: "IP address changed",
  mac_changed: "MAC address changed",
  service_failed: "Service failed",
  service_recovered: "Service recovered",
  exposure_changed: "Open ports changed",
  gateway_down: "Gateway unreachable",
  gateway_up: "Gateway reachable",
  dns_failed: "DNS failing",
  dns_recovered: "DNS recovered",
  internet_down: "Internet outage",
  internet_up: "Internet restored",
  high_utilization: "High utilization",
  cert_expiring: "Certificate expiring",
  network_changed: "Network changed",
  integration_failed: "Integration failed",
};

export function monitorTarget(m: Pick<Monitor, "kind" | "target" | "port">) {
  if (m.kind === "http") return m.target;
  const host = m.target || "device address";
  return m.port ? `${host.includes(":") ? `[${host}]` : host}:${m.port}` : host;
}

/** "Wi-Fi (en0)", or just "lo0" when the system has no friendlier name. */
export const ifaceLabel = (i: Pick<Iface, "label" | "name">) => (i.label && i.label !== i.name ? `${i.label} (${i.name})` : i.name);

/** Numeric order for IPv4, so .9 sorts before .10. */
export function ipKey(ip: string | null) {
  if (!ip) return "~";
  return ip.includes(".") ? ip.split(".").map((o) => o.padStart(3, "0")).join(".") : `:${ip}`;
}
