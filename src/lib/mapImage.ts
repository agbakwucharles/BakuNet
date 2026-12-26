import { deviceName, primaryIp, STATUS_LABELS } from "./format";
import { facingSides, LINK_LABELS, SIZE, type LinkKind, type MapEdge, type MapNode, type NodeSide } from "./topology";

const DIRECTION: Record<NodeSide, [number, number]> = { top: [0, -1], bottom: [0, 1], left: [-1, 0], right: [1, 0] };
function anchor(n: MapNode, side: NodeSide): [number, number] {
  const [dx, dy] = DIRECTION[side];
  return [n.position.x + ((n.width ?? 0) * (1 + dx)) / 2, n.position.y + ((n.height ?? 0) * (1 + dy)) / 2];
}

/** Draw the map onto a canvas. This avoids a DOM screenshot library, and works offline. */
export async function mapToPng(nodes: MapNode[], edges: MapEdge[], title: string): Promise<Uint8Array> {
  const css = getComputedStyle(document.documentElement);
  const color = (name: string) => css.getPropertyValue(name).trim();
  const [pad, foot, head] = [32, 34, 28];
  const x0 = Math.min(...nodes.map((n) => n.position.x)) - pad;
  const y0 = Math.min(...nodes.map((n) => n.position.y)) - pad - head;
  const w = Math.max(660, Math.max(...nodes.map((n) => n.position.x + (n.width ?? 0))) + pad - x0);
  const h = Math.max(...nodes.map((n) => n.position.y + (n.height ?? 0))) + pad + foot - y0;
  const scale = Math.min(2, 8000 / w, 8000 / h);
  const canvas = document.createElement("canvas");
  canvas.width = Math.ceil(w * scale);
  canvas.height = Math.ceil(h * scale);
  const c = canvas.getContext("2d");
  if (!c) throw new Error("The image could not be drawn");
  c.scale(scale, scale);
  c.fillStyle = color("--background");
  c.fillRect(0, 0, w, h);
  c.translate(-x0, -y0);
  const font = "-apple-system, 'Segoe UI', Cantarell, sans-serif";
  const text = (s: string, x: number, y: number, max: number, style: string, fill: string) => {
    c.font = `${style} ${font}`;
    c.fillStyle = fill;
    let t = s;
    while (t.length > 1 && c.measureText(t).width > max) t = `${t.slice(0, t.endsWith("…") ? -2 : -1)}…`;
    c.fillText(t, x, y);
  };
  const styles: Record<LinkKind, [string, number, number[]]> = {
    verified: [color("--ok"), 2.5, []],
    observed: [color("--faint"), 1, []],
    inferred: [color("--faint"), 1, [4, 4]],
    documented: [color("--series-1"), 2, []],
  };
  const stroke = (k: LinkKind) => {
    const [s, lw, dash] = styles[k];
    c.strokeStyle = s;
    c.lineWidth = lw;
    c.setLineDash(dash);
  };

  for (const n of nodes) {
    if (n.type !== "area") continue;
    c.setLineDash([4, 4]);
    c.strokeStyle = color("--strong");
    c.lineWidth = 1;
    c.strokeRect(n.position.x, n.position.y, n.width ?? 0, n.height ?? 0);
    text(n.data.group.name, n.position.x + 8, n.position.y + 15, (n.width ?? 0) - 16, "500 11px", color("--muted"));
  }
  const byId = new Map(nodes.map((n) => [n.id, n]));
  for (const e of edges) {
    const [a, b] = [byId.get(e.source), byId.get(e.target)];
    if (!a || !b) continue;
    const [sa, sb] = facingSides(a, b);
    const [ax, ay] = anchor(a, sa);
    const [bx, by] = anchor(b, sb);
    const bend = Math.max(16, (sa === "top" || sa === "bottom" ? Math.abs(by - ay) : Math.abs(bx - ax)) / 2);
    const [da, db] = [DIRECTION[sa], DIRECTION[sb]];
    stroke(e.data!.kind);
    c.beginPath();
    c.moveTo(ax, ay);
    c.bezierCurveTo(ax + da[0] * bend, ay + da[1] * bend, bx + db[0] * bend, by + db[1] * bend, bx, by);
    c.stroke();
    if (typeof e.label === "string") text(e.label, (ax + bx) / 2 + 4, (ay + by) / 2, 160, "10px", color("--muted"));
  }
  c.setLineDash([]);
  for (const n of nodes) {
    if (n.type === "area") continue;
    const { x, y } = n.position;
    c.fillStyle = color(n.type === "device" ? "--surface" : "--raised");
    c.strokeStyle = color("--strong");
    c.lineWidth = 1;
    c.beginPath();
    c.roundRect(x, y, n.width ?? 0, n.height ?? 0, 4);
    c.fill();
    c.stroke();
    if (n.type === "segment") text(n.data.label, x + 12, y + 24, SIZE.segment[0] - 24, "500 12px", color("--foreground"));
    if (n.type === "group") {
      text(n.data.group.name, x + 10, y + 19, SIZE.group[0] - 20, "600 12px", color("--foreground"));
      text(`${n.data.online} of ${n.data.count} online`, x + 10, y + 35, SIZE.group[0] - 20, "11px", color("--muted"));
    }
    if (n.type === "device") {
      const d = n.data.device;
      text(deviceName(d), x + 10, y + 19, SIZE.device[0] - 20, "600 12px", color("--foreground"));
      const status = STATUS_LABELS[d.status];
      text(primaryIp(d) ?? "no address", x + 10, y + 35, SIZE.device[0] - 90, "11px", color("--muted"));
      c.textAlign = "right";
      text(status, x + SIZE.device[0] - 10, y + 35, 76, "11px", color({ online: "--ok", uncertain: "--warn", offline: "--bad", unknown: "--faint" }[d.status]));
      c.textAlign = "left";
    }
  }
  text(title, x0 + pad, y0 + 26, w - 2 * pad, "600 14px", color("--foreground"));
  let lx = x0 + pad;
  for (const k of Object.keys(LINK_LABELS) as LinkKind[]) {
    stroke(k);
    c.beginPath();
    c.moveTo(lx, y0 + h - 18);
    c.lineTo(lx + 22, y0 + h - 18);
    c.stroke();
    text(LINK_LABELS[k][0], lx + 28, y0 + h - 14, 130, "11px", color("--muted"));
    lx += 160;
  }
  const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/png"));
  if (!blob) throw new Error("The image could not be created");
  return new Uint8Array(await blob.arrayBuffer());
}
