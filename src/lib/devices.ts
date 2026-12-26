import { deviceName, ipKey, primaryIp } from "./format";
import type { Device } from "./types";

export type SortKey = "status" | "name" | "ip" | "vendor" | "category" | "latency" | "firstSeen" | "lastSeen";
export interface Filter {
  search: string;
  status: string;
  category: string;
  group: string;
  tag: string;
  show: "active" | "unrecognized" | "favorites" | "archived";
}
export const NO_FILTER: Filter = { search: "", status: "", category: "", group: "", tag: "", show: "active" };

const RANK = { offline: 3, unknown: 2, uncertain: 1, online: 0 };

export function matches(d: Device, search: string) {
  const text = [deviceName(d), d.hostname, d.mac, d.vendor, d.model, d.os, d.notes, ...d.tags, ...d.addresses.map((a) => a.ip)].filter(Boolean).join("\n").toLowerCase();
  return search
    .toLowerCase()
    .split(/\s+/)
    .every((w) => text.includes(w));
}

export function filterDevices(devices: Device[], f: Filter) {
  return devices.filter(
    (d) =>
      d.archived === (f.show === "archived") &&
      (f.show !== "unrecognized" || !d.recognized) &&
      (f.show !== "favorites" || d.favorite) &&
      (!f.status || d.status === f.status) &&
      (!f.category || d.category === f.category) &&
      (!f.group || (f.group === "none" ? !d.groupId : d.groupId === f.group)) &&
      (!f.tag || d.tags.includes(f.tag)) &&
      matches(d, f.search),
  );
}

export function sortDevices(devices: Device[], key: SortKey, desc: boolean) {
  const value = (d: Device): string | number | null => {
    switch (key) {
      case "status":
        return RANK[d.status];
      case "name":
        return deviceName(d).toLowerCase();
      case "ip":
        return ipKey(primaryIp(d));
      case "vendor":
        return d.vendor?.toLowerCase() ?? null;
      case "category":
        return d.category === "unknown" ? null : d.category;
      case "latency":
        return d.lastLatencyMs;
      case "firstSeen":
        return d.firstSeen;
      case "lastSeen":
        return d.lastSeen;
    }
  };
  // Missing values stay last in both directions.
  return devices
    .map((d) => ({ d, v: value(d), n: deviceName(d) }))
    .sort((a, b) => {
      if (a.v === null || b.v === null) return a.v === b.v ? a.n.localeCompare(b.n) : a.v === null ? 1 : -1;
      const c = a.v < b.v ? -1 : a.v > b.v ? 1 : 0;
      return (desc ? -c : c) || a.n.localeCompare(b.n);
    })
    .map((x) => x.d);
}
