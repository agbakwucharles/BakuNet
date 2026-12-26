import type { Edge, Node } from "@xyflow/react";
import { deviceName, ipKey, primaryIp } from "./format";
import type { Device, Group, Network, Position, TopoLink } from "./types";

export type LinkKind = "verified" | "observed" | "inferred" | "documented";
export const LINK_LABELS: Record<LinkKind, [string, string]> = {
  verified: ["Verified link", "Reported by a switch or router over LLDP"],
  observed: ["Same network segment", "The device was seen directly on this segment. The cabling is not known."],
  inferred: ["Assumed segment", "The address is in this range, but the device was not seen directly"],
  documented: ["Documented link", "Added by you"],
};

export type DeviceNode = Node<{ device: Device; dim: boolean }, "device">;
export type SegmentNode = Node<{ label: string; count: number }, "segment">;
export type GroupNode = Node<{ group: Group; count: number; online: number; dim: boolean }, "group">;
export type AreaNode = Node<{ group: Group }, "area">;
export type MapNode = DeviceNode | SegmentNode | GroupNode | AreaNode;
export type MapEdge = Edge<{ kind: LinkKind; linkId?: string }>;

export const SIZE = { device: [176, 46], segment: [190, 40], group: [176, 46] } as const;
const GAP_X = 20;
const GAP_Y = 22;
const PAD = 16;
const PER_ROW = 4;
export const SEGMENT = "segment";
/** Seen on the link itself, not only through a name server or a routed reply. */
const DIRECT = new Set(["local", "arp", "ndp", "mdns", "ssdp"]);

interface Input {
  devices: Device[];
  groups: Group[];
  links: TopoLink[];
  positions: Position[];
  network: Network | null;
  search?: string;
}

export type NodeSide = "top" | "bottom" | "left" | "right";
/** The two sides that face each other, so a line does not loop around its own nodes. */
export function facingSides(a: MapNode, b: MapNode): [NodeSide, NodeSide] {
  if (b.position.y >= a.position.y + (a.height ?? 0)) return ["bottom", "top"];
  if (a.position.y >= b.position.y + (b.height ?? 0)) return ["top", "bottom"];
  return a.position.x < b.position.x ? ["right", "left"] : ["left", "right"];
}

const box = (kind: keyof typeof SIZE) => ({ width: SIZE[kind][0], height: SIZE[kind][1], measured: { width: SIZE[kind][0], height: SIZE[kind][1] } });

/**
 * Build the map from what is known. A device hangs off the network segment unless a verified or
 * documented link says how it is really connected. Nothing here guesses at cabling.
 */
export function buildGraph({ devices, groups, links, positions, network, search = "" }: Input): { nodes: MapNode[]; edges: MapEdge[] } {
  const all = devices.filter((d) => !d.archived).sort((a, b) => ipKey(primaryIp(a)).localeCompare(ipKey(primaryIp(b))));
  const saved = new Map(positions.map((p) => [p.id, p]));
  const collapsed = new Map(groups.filter((g) => g.collapsed && all.some((d) => d.groupId === g.id)).map((g) => [g.id, g]));
  const nodeOf = (d: Device) => (d.groupId && collapsed.has(d.groupId) ? `group:${d.groupId}` : d.id);
  const byId = new Map(all.map((d) => [d.id, d]));
  const q = search.trim().toLowerCase();
  const hit = (d: Device) => !q || [deviceName(d), d.mac, d.vendor, d.hostname, ...d.tags, ...d.addresses.map((a) => a.ip)].some((v) => v?.toLowerCase().includes(q));

  // Edges first: which devices have a known physical link?
  const edges = new Map<string, MapEdge>();
  const linked = new Set<string>();
  const gateway = all.find((d) => d.isGateway);
  for (const l of links) {
    const [a, b] = [byId.get(l.source), byId.get(l.target)];
    if (!a || !b) continue;
    const [source, target] = [nodeOf(a), nodeOf(b)];
    if (source === target) continue;
    const kind: LinkKind = l.provenance === "lldp" ? "verified" : "documented";
    const id = source.includes(":") || target.includes(":") ? `${source}~${target}~${kind}` : l.id;
    edges.set(id, { id, source, target, label: l.label || undefined, data: { kind, linkId: l.provenance === "manual" ? l.id : undefined } });
  }
  // Only a chain that leads back to the segment replaces the segment line, or an island would float free.
  const adjacency = new Map<string, string[]>();
  for (const l of links) {
    adjacency.set(l.source, [...(adjacency.get(l.source) ?? []), l.target]);
    adjacency.set(l.target, [...(adjacency.get(l.target) ?? []), l.source]);
  }
  const seen = new Set<string>();
  for (const start of [...(gateway ? [gateway] : []), ...all.filter((d) => d !== gateway)]) {
    if (seen.has(start.id)) continue;
    seen.add(start.id);
    const queue = [start.id];
    while (queue.length) {
      for (const next of adjacency.get(queue.shift()!) ?? []) {
        if (seen.has(next) || !byId.has(next)) continue;
        seen.add(next);
        linked.add(next);
        queue.push(next);
      }
    }
  }
  for (const d of all) {
    if (linked.has(d.id)) continue;
    const kind: LinkKind = d.isGateway || d.sources.some((s) => DIRECT.has(s)) ? "observed" : "inferred";
    const node = nodeOf(d);
    const id = `seg~${node}`;
    if (edges.get(id)?.data?.kind === "observed") continue;
    const up = d.isGateway && node === d.id;
    edges.set(id, { id, source: up ? node : SEGMENT, target: up ? SEGMENT : node, data: { kind } });
  }

  // Automatic layout: gateway on top, the segment below it, then blocks of devices per group.
  const auto = new Map<string, { x: number; y: number }>();
  const [w, h] = SIZE.device;
  const blocks: { key: string; ids: string[] }[] = [];
  const loose = all.filter((d) => !d.isGateway && !(d.groupId && groups.some((g) => g.id === d.groupId))).map((d) => d.id);
  if (loose.length) blocks.push({ key: "", ids: loose });
  for (const g of groups) {
    const ids = collapsed.has(g.id) ? [`group:${g.id}`] : all.filter((d) => d.groupId === g.id && !d.isGateway).map((d) => d.id);
    if (ids.length) blocks.push({ key: g.id, ids });
  }
  let x = 0;
  for (const b of blocks) {
    // Blocks keep roughly the shape of a window, however many devices there are.
    const cols = Math.min(Math.max(PER_ROW, Math.ceil(Math.sqrt((b.ids.length * 1.6 * (h + GAP_Y)) / (w + GAP_X)))), b.ids.length);
    b.ids.forEach((id, i) => auto.set(id, { x: x + (i % cols) * (w + GAP_X), y: 200 + Math.floor(i / cols) * (h + GAP_Y) }));
    x += cols * (w + GAP_X) + 2 * PAD + GAP_X;
  }
  const center = Math.max(0, x - 2 * PAD - 2 * GAP_X) / 2;
  if (gateway) auto.set(gateway.id, { x: center - w / 2, y: 0 });
  auto.set(SEGMENT, { x: center - SIZE.segment[0] / 2, y: 94 });
  const at = (id: string) => {
    const p = saved.get(id) ?? auto.get(id) ?? { x: 0, y: 0 };
    return { x: p.x, y: p.y };
  };

  const nodes: MapNode[] = [];
  for (const g of groups) {
    const members = all.filter((d) => d.groupId === g.id);
    if (!members.length) continue;
    if (collapsed.has(g.id)) {
      nodes.push({ id: `group:${g.id}`, type: "group", position: at(`group:${g.id}`), ...box("group"), connectable: false, data: { group: g, count: members.length, online: members.filter((d) => d.status === "online").length, dim: !members.some(hit) } });
      continue;
    }
    const pts = members.map((d) => at(d.id));
    const [x0, y0] = [Math.min(...pts.map((p) => p.x)) - PAD, Math.min(...pts.map((p) => p.y)) - PAD - 18];
    const [x1, y1] = [Math.max(...pts.map((p) => p.x)) + w + PAD, Math.max(...pts.map((p) => p.y)) + h + PAD];
    nodes.push({ id: `area:${g.id}`, type: "area", position: { x: x0, y: y0 }, width: x1 - x0, height: y1 - y0, measured: { width: x1 - x0, height: y1 - y0 }, draggable: false, selectable: false, connectable: false, focusable: false, zIndex: -1, data: { group: g } });
  }
  if (network && all.length) nodes.push({ id: SEGMENT, type: "segment", position: at(SEGMENT), ...box("segment"), connectable: false, data: { label: network.cidr || network.name, count: all.length } });
  for (const d of all) if (nodeOf(d) === d.id) nodes.push({ id: d.id, type: "device", position: at(d.id), ...box("device"), data: { device: d, dim: !hit(d) } });
  const placed = new Map(nodes.map((n) => [n.id, n]));
  return {
    nodes,
    edges: [...edges.values()].flatMap((e) => {
      const [a, b] = [placed.get(e.source), placed.get(e.target)];
      if (!a || !b) return [];
      const [sourceHandle, targetHandle] = facingSides(a, b);
      return [{ ...e, sourceHandle, targetHandle }];
    }),
  };
}
