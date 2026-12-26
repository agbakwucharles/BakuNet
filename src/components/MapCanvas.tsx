import { applyNodeChanges, Background, BackgroundVariant, ConnectionMode, Handle, Position as Side, ReactFlow, type Connection, type EdgeTypes, type NodeProps, type NodeTypes, type ReactFlowInstance } from "@xyflow/react";
import { ChevronRight, Network as NetIcon } from "lucide-react";
import { useMemo, useState } from "react";
import { call } from "@/lib/api";
import { deviceName, primaryIp } from "@/lib/format";
import { buildGraph, type AreaNode, type DeviceNode, type GroupNode, type LinkKind, type MapEdge, type MapNode, type SegmentNode } from "@/lib/topology";
import type { Group, Position, TopoLink } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt, useApp } from "@/store";
import { Empty, Loading, Status } from "./common";
import { DeviceIcon } from "./DeviceIcon";

const handles = (
  <>
    {[Side.Top, Side.Right, Side.Bottom, Side.Left].map((s) => (
      <Handle key={s} id={s} type="source" position={s} />
    ))}
  </>
);
const card = "flex h-full w-full items-center gap-2 rounded border border-border bg-surface px-2 transition-opacity";
export const toggleGroup = (g: Group) => attempt(() => call("group_save", { id: g.id, name: g.name, collapsed: !g.collapsed }));

const nodeTypes = {
  device: ({ data: { device: d, dim }, selected }: NodeProps<DeviceNode>) => (
    <div className={cn(card, selected && "border-accent", d.status === "offline" && "border-dashed", dim && "opacity-25")}>
      {handles}
      <DeviceIcon category={d.category} icon={d.icon} className="size-4.5 shrink-0 text-muted" />
      <div className="min-w-0 flex-1 leading-tight">
        <div className="truncate text-xs font-medium">{deviceName(d)}</div>
        <div className="truncate text-[11px] text-faint tabular-nums">{primaryIp(d) ?? "no address"}</div>
      </div>
      <Status value={d.status} iconOnly />
    </div>
  ),
  segment: ({ data }: NodeProps<SegmentNode>) => (
    <div className={cn(card, "justify-center bg-raised")}>
      {handles}
      <NetIcon className="size-4 text-muted" aria-hidden />
      <span className="truncate text-xs tabular-nums">{data.label}</span>
    </div>
  ),
  group: ({ data: { group, count, online, dim }, selected }: NodeProps<GroupNode>) => (
    <div className={cn(card, "bg-raised shadow-[3px_3px_0_var(--border)]", selected && "border-accent", dim && "opacity-25")}>
      {handles}
      <button type="button" aria-label={`Expand ${group.name}`} title="Expand" className="nodrag rounded p-0.5 hover:bg-surface" onClick={() => void toggleGroup(group)}>
        <ChevronRight className="size-4" />
      </button>
      <div className="min-w-0 leading-tight">
        <div className="truncate text-xs font-medium">{group.name}</div>
        <div className="text-[11px] text-faint">
          {online} of {count} online
        </div>
      </div>
    </div>
  ),
  area: ({ data: { group } }: NodeProps<AreaNode>) => (
    <div className="h-full w-full rounded border border-dashed border-strong bg-raised/25">
      <button type="button" aria-label={`Collapse ${group.name}`} title="Collapse" className="pointer-events-auto flex h-6 items-center gap-1 px-2 text-[11px] font-medium text-muted hover:text-foreground" onClick={() => void toggleGroup(group)}>
        <ChevronRight className="size-3 rotate-90" />
        {group.name}
      </button>
    </div>
  ),
} satisfies NodeTypes;
const edgeTypes: EdgeTypes = {};

export const LINK_STYLE: Record<LinkKind, { stroke: string; strokeWidth: number; strokeDasharray?: string }> = {
  verified: { stroke: "var(--ok)", strokeWidth: 2.5 },
  observed: { stroke: "var(--faint)", strokeWidth: 1 },
  inferred: { stroke: "var(--faint)", strokeWidth: 1, strokeDasharray: "4 4" },
  documented: { stroke: "var(--series-1)", strokeWidth: 2 },
};

export interface MapHandle {
  flow: ReactFlowInstance<MapNode, MapEdge>;
}
interface Props {
  search?: string;
  /** Small, non-interactive version for the dashboard. */
  preview?: boolean;
  linking?: boolean;
  onInit?: (flow: ReactFlowInstance<MapNode, MapEdge>) => void;
  onLink?: (source: string, target: string) => void;
  onEdge?: (edge: MapEdge) => void;
}

export function MapCanvas({ search = "", preview = false, linking = false, onInit, onLink, onEdge }: Props) {
  const { devices, groups, net, selected, select, settings } = useApp();
  const topo = useQuery<{ positions: Position[]; links: TopoLink[] }>("topology_get", {}, { events: ["topology", "network"] });
  // Positions moved since the last load. A reset or another load replaces them.
  const [moved, setMoved] = useState<{ base: unknown; at: Record<string, Position> }>({ base: null, at: {} });
  const at = moved.base === topo.data ? moved.at : null;
  const graph = useMemo(
    () => (devices && topo.data ? buildGraph({ devices, groups, links: topo.data.links, positions: [...topo.data.positions, ...Object.values(at ?? {})], network: net?.network ?? null, search }) : null),
    [devices, groups, topo.data, at, net?.network, search],
  );
  const nodes = useMemo(() => graph?.nodes.map((n) => (n.id === selected ? { ...n, selected: true } : n)), [graph, selected]);
  const edges = useMemo(() => graph?.edges.map((e) => {
        // Only documented links can be selected. The others must not catch clicks meant for what is below them.
        const editable = Boolean(e.data?.linkId);
        return { ...e, style: { ...LINK_STYLE[e.data!.kind], pointerEvents: editable ? undefined : ("none" as const) }, focusable: editable, selectable: editable, interactionWidth: editable ? 14 : 0 };
      }), [graph]);

  if (!nodes || !edges) return <Loading />;
  if (nodes.length === 0) return <Empty icon={NetIcon} title="Nothing to map yet">Scan the network to place its devices here.</Empty>;
  return (
    <ReactFlow<MapNode, MapEdge>
      key={net?.network?.id}
      colorMode={settings?.theme ?? "dark"}
      className={cn(linking && "linking")}
      nodes={nodes}
      edges={edges}
      nodeTypes={nodeTypes}
      edgeTypes={edgeTypes}
      connectionMode={ConnectionMode.Loose}
      fitView
      fitViewOptions={{ padding: preview ? 0.08 : 0.15, maxZoom: 1.1 }}
      minZoom={0.1}
      maxZoom={2.5}
      onInit={onInit}
      nodesDraggable={!preview}
      nodesConnectable={linking}
      elementsSelectable={!preview}
      panOnDrag={!preview}
      zoomOnScroll={!preview}
      zoomOnPinch={!preview}
      zoomOnDoubleClick={false}
      preventScrolling={!preview}
      deleteKeyCode={null}
      onlyRenderVisibleElements={nodes.length > 150}
      onNodesChange={(changes) => {
        const moves = changes.filter((c) => c.type === "position" && c.position);
        if (!moves.length) return;
        const next = applyNodeChanges(moves, nodes);
        const ids = new Set(moves.map((c) => ("id" in c ? c.id : "")));
        const positions = next.filter((n) => ids.has(n.id)).map((n) => ({ id: n.id, ...n.position }));
        setMoved({ base: topo.data, at: { ...at, ...Object.fromEntries(positions.map((p) => [p.id, p])) } });
      }}
      onNodeDragStop={(_, __, dragged) => {
        // Pin everything where it is now, so later discoveries cannot shuffle an arranged map.
        const now = new Map(dragged.map((n) => [n.id, n.position]));
        const positions = nodes.filter((n) => n.type !== "area").map((n) => ({ id: n.id, ...(now.get(n.id) ?? n.position) }));
        void attempt(() => call("topology_save_positions", { positions }));
      }}
      onNodeClick={(_, n) => n.type === "device" && select(n.id)}
      onPaneClick={() => !preview && select(null)}
      onConnect={(c: Connection) => onLink?.(c.source, c.target)}
      onEdgeClick={(_, e) => e.data?.linkId && onEdge?.(e)}
    >
      {!preview && <Background variant={BackgroundVariant.Dots} gap={24} size={1} color="var(--border)" />}
    </ReactFlow>
  );
}
