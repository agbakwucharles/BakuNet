import { expect, test } from "vitest";
import { isLonely, withGaps } from "@/components/charts";
import { applyBandwidth } from "@/store";
import { device, settings } from "@/test/fixtures";
import { filterDevices, NO_FILTER, sortDevices } from "./devices";
import { ago, bytes, duration, monitorTarget, ms, NONE, percent, rate } from "./format";
import { newMonitor } from "./monitors";
import { buildGraph, SEGMENT } from "./topology";

test("missing values never look like zero", () => {
  expect([bytes(null), rate(undefined, "bits"), ms(null), percent(null)]).toEqual([NONE, NONE, NONE, NONE]);
  expect([bytes(0), rate(0, "bits"), percent(0)]).toEqual(["0 B", "0 bit/s", "0%"]);
});

test("units", () => {
  expect(rate(25_500_000, "bits")).toBe("25.5 Mbit/s");
  expect(rate(8_000, "bytes")).toBe("1.00 kB/s");
  expect(bytes(1_500_000_000)).toBe("1.50 GB");
  expect(duration(90_061_000)).toBe("1d 1h");
  expect(ago(0)).toBe("never");
  expect(ago(1000, 1000 + 5 * 60_000)).toBe("5 min ago");
});

test("uptime is never rounded up to perfect", () => {
  expect(percent(99.9999)).toBe("99.99%");
  expect(percent(100)).toBe("100%");
});

test("a chart breaks where nothing was measured", () => {
  const rows = withGaps([{ ts: 0, v: 1 }, { ts: 10, v: 2 }, { ts: 100, v: 3 }], 10);
  expect(rows.map((r) => r.v)).toEqual([1, 2, undefined, 3]);
  expect(rows.map((_, i) => isLonely(rows, i, "v"))).toEqual([false, false, false, true]);
});

test("devices filter by every field and sort addresses as numbers", () => {
  const list = [device("a", { vendor: "Acme" }, "10.0.0.10"), device("b", { tags: ["lab"] }, "10.0.0.9"), device("c", { archived: true }), device("d", { recognized: false })];
  const names = (f: object) => filterDevices(list, { ...NO_FILTER, ...f }).map((d) => d.id);
  expect(names({})).toEqual(["a", "b", "d"]);
  expect(names({ search: "ACME 0.10" })).toEqual(["a"]);
  expect(names({ tag: "lab" })).toEqual(["b"]);
  expect(names({ show: "archived" })).toEqual(["c"]);
  expect(names({ show: "unrecognized" })).toEqual(["d"]);
  expect(sortDevices(list.slice(0, 2), "ip", false).map((d) => d.id)).toEqual(["b", "a"]);
  expect(sortDevices(list, "vendor", true)[0]?.id).toBe("a");
  expect(sortDevices(list, "vendor", false)[0]?.id).toBe("a");
});

test("live samples append per interface and stay bounded", () => {
  const u = { name: "en0", rxTotal: 1, txTotal: 1, sessionRx: 1, sessionTx: 1, peakRxBps: 1, peakTxBps: 1, utilizationPct: null, rxBps: 5, txBps: 6 };
  let live = {};
  for (let ts = 0; ts < 400; ts++) live = applyBandwidth(live, [{ ...u, ts }]);
  const en0 = (live as Record<string, { samples: { ts: number }[] }>).en0!;
  expect(en0.samples).toHaveLength(300);
  expect(en0.samples.at(-1)?.ts).toBe(399);
});

test("monitors follow a device's address unless they check a URL", () => {
  expect(newMonitor(settings, "ssh", "10.0.0.5", "id", "NAS")).toMatchObject({ target: "", port: 22, deviceId: "id", name: "NAS SSH" });
  expect(newMonitor(settings, "https", "fe80::1", "id").target).toBe("https://[fe80::1]/");
  expect(monitorTarget({ kind: "tcp", target: "::1", port: 22 })).toBe("[::1]:22");
});

const network = { id: "n", name: "LAN", gatewayIp: null, gatewayMac: null, cidr: "10.0.0.0/24", lastSeen: 0 };
const base = { groups: [], links: [], positions: [], network };
const link = (source: string, target: string, provenance: "manual" | "lldp") => ({ id: `${source}${target}`, source, target, label: "", medium: "ethernet", provenance });

test("the map only claims what is known", () => {
  const devices = [device("gw", { isGateway: true }, "10.0.0.1"), device("sw", {}, "10.0.0.2"), device("nas", {}, "10.0.0.3"), device("far", { sources: ["router"] }, "10.0.0.4"), device("old", { archived: true })];
  const { nodes, edges } = buildGraph({ ...base, devices, links: [link("sw", "nas", "lldp"), link("gw", "missing", "manual")] });
  expect(nodes.map((n) => n.id).sort()).toEqual(["far", "gw", "nas", SEGMENT, "sw"].sort());
  const kinds = Object.fromEntries(edges.map((e) => [[e.source, e.target].sort().join("-"), e.data?.kind]));
  // The NAS hangs off the switch, so it gets no segment line. The switch keeps its own.
  expect(kinds).toEqual({ "gw-segment": "observed", "segment-sw": "observed", "nas-sw": "verified", "far-segment": "inferred" });
});

test("collapsed groups merge devices and their links", () => {
  const groups = [{ id: "g", name: "Rack", collapsed: true }];
  const devices = [device("a", { groupId: "g" }), device("b", { groupId: "g", status: "offline" }), device("c")];
  const { nodes, edges } = buildGraph({ ...base, groups, devices, links: [link("a", "b", "manual"), link("a", "c", "manual")] });
  expect(nodes.find((n) => n.type === "group")?.data).toMatchObject({ count: 2, online: 1 });
  expect(nodes.some((n) => n.id === "a")).toBe(false);
  expect(edges.filter((e) => e.data?.kind === "documented")).toHaveLength(1);
});

test("saved positions win over the automatic layout, which never overlaps", () => {
  const devices = Array.from({ length: 60 }, (_, i) => device(`d${i}`, {}, `10.0.0.${i + 2}`));
  const { nodes } = buildGraph({ ...base, devices, positions: [{ id: "d0", x: -500, y: 7 }] });
  expect(nodes.find((n) => n.id === "d0")?.position).toEqual({ x: -500, y: 7 });
  for (const a of nodes)
    for (const b of nodes)
      if (a.id < b.id) expect(Math.abs(a.position.x - b.position.x) >= (a.width ?? 0) || Math.abs(a.position.y - b.position.y) >= (a.height ?? 0)).toBe(true);
});
