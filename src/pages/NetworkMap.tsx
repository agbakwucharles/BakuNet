import type { ReactFlowInstance } from "@xyflow/react";
import { ImageDown, Link2, Maximize, RotateCcw, ZoomIn, ZoomOut } from "lucide-react";
import { useState } from "react";
import { DeviceActions, DeviceWorkspace } from "@/components/DeviceWorkspace";
import { LINK_STYLE, MapCanvas } from "@/components/MapCanvas";
import { DiscoveryButton } from "@/components/Shell";
import { SplitView } from "@/components/SplitView";
import { Confirm, Page } from "@/components/common";
import { Button, Dialog, Field, IconButton, Input, Select, Tip } from "@/components/ui";
import { call } from "@/lib/api";
import { deviceName } from "@/lib/format";
import { mapToPng } from "@/lib/mapImage";
import { LINK_LABELS, type LinkKind, type MapEdge, type MapNode } from "@/lib/topology";
import { attempt, useApp } from "@/store";

const MEDIA = [
  { value: "ethernet", label: "Ethernet cable" },
  { value: "fiber", label: "Fiber" },
  { value: "wifi", label: "Wi-Fi" },
  { value: "virtual", label: "Virtual" },
  { value: "other", label: "Other" },
];

function LinkDialog({ source, target, onClose }: { source: string; target: string; onClose: () => void }) {
  const devices = useApp((s) => s.devices);
  const [label, setLabel] = useState("");
  const [medium, setMedium] = useState("ethernet");
  const name = (id: string) => {
    const d = devices?.find((x) => x.id === id);
    return d ? deviceName(d) : id;
  };
  const save = async () => {
    if (await attempt(() => call("topology_link_add", { link: { id: "", source, target, label, medium, provenance: "manual" } }), "Link added")) onClose();
  };
  return (
    <Dialog
      open
      title="Document a link"
      description={`${name(source)} to ${name(target)}`}
      onClose={onClose}
      footer={
        <Button variant="primary" onClick={() => void save()}>
          Add link
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label="Connection">
          <Select label="Connection" value={medium} options={MEDIA} onChange={setMedium} />
        </Field>
        <Field label="Label" hint="Optional, such as the switch port">
          <Input autoFocus value={label} maxLength={80} onChange={(e) => setLabel(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void save()} />
        </Field>
      </div>
    </Dialog>
  );
}

function Legend() {
  return (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-1 border-t bg-surface px-4 py-1.5 text-xs text-muted">
      {(Object.keys(LINK_LABELS) as LinkKind[]).map((k) => (
        <Tip key={k} text={LINK_LABELS[k][1]}>
          <span tabIndex={0} className="flex items-center gap-2">
            <svg width="26" height="6" aria-hidden>
              <line x1="0" y1="3" x2="26" y2="3" style={LINK_STYLE[k]} />
            </svg>
            {LINK_LABELS[k][0]}
          </span>
        </Tip>
      ))}
    </div>
  );
}

export default function NetworkMap() {
  const { devices, selected, select, net } = useApp();
  const [search, setSearch] = useState("");
  const [linking, setLinking] = useState(false);
  const [link, setLink] = useState<{ source: string; target: string } | null>(null);
  const [edge, setEdge] = useState<MapEdge | null>(null);
  const [reset, setReset] = useState(false);
  const [flow, setFlow] = useState<ReactFlowInstance<MapNode, MapEdge> | null>(null);
  const [saving, setSaving] = useState(false);
  const current = devices?.find((d) => d.id === selected);

  const exportImage = async () => {
    if (!flow) return;
    setSaving(true);
    await attempt(
      async () => call<string>("topology_export", await mapToPng(flow.getNodes(), flow.getEdges(), net?.network?.name ?? "Network")),
      (p: string) => `Saved to ${p}`,
    );
    setSaving(false);
  };

  return (
    <Page
      flush
      title="Network Map"
      actions={
        <>
          <Input type="search" aria-label="Highlight devices" placeholder="Highlight devices" value={search} onChange={(e) => setSearch(e.target.value)} className="w-44" />
          <Button aria-pressed={linking} className={linking ? "border-accent" : ""} onClick={() => setLinking(!linking)}>
            <Link2 />
            {linking ? "Done linking" : "Add links"}
          </Button>
          <Button onClick={() => setReset(true)}>
            <RotateCcw />
            Arrange automatically
          </Button>
          <Button busy={saving} disabled={!flow} onClick={() => void exportImage()}>
            <ImageDown />
            Export image
          </Button>
          <DiscoveryButton />
        </>
      }
    >
      <SplitView id="map" flush title={current ? deviceName(current) : ""} onClose={() => select(null)} actions={current && <DeviceActions key={current.id} device={current} />} side={current && <DeviceWorkspace key={current.id} device={current} />}>
        <div className="flex h-full flex-col">
          {linking && <p className="border-b bg-raised px-4 py-1.5 text-xs">Drag from the edge of one device to another to document how they are connected. Select a blue link to remove it.</p>}
          <div className="relative min-h-0 flex-1">
            <MapCanvas search={search} linking={linking} onInit={setFlow} onLink={(source, target) => setLink({ source, target })} onEdge={setEdge} />
            {flow && (
              <div className="absolute bottom-3 left-3 flex flex-col rounded border border-border bg-surface">
                <IconButton label="Zoom in" side="right" onClick={() => void flow.zoomIn()}>
                  <ZoomIn />
                </IconButton>
                <IconButton label="Zoom out" side="right" onClick={() => void flow.zoomOut()}>
                  <ZoomOut />
                </IconButton>
                <IconButton label="Fit to window" side="right" onClick={() => void flow.fitView({ padding: 0.15, maxZoom: 1.1 })}>
                  <Maximize />
                </IconButton>
              </div>
            )}
          </div>
          <Legend />
        </div>
      </SplitView>
      {link && <LinkDialog {...link} onClose={() => setLink(null)} />}
      <Confirm open={edge !== null} title="Remove link" action="Remove link" body="This removes the link you documented. The devices stay." onClose={() => setEdge(null)} onConfirm={() => attempt(() => call("topology_link_delete", { id: edge?.data?.linkId }))} />
      <Confirm open={reset} title="Arrange automatically" action="Arrange map" body="This replaces the positions you set by dragging. Links and groups stay." onClose={() => setReset(false)} onConfirm={() => attempt(() => call("topology_reset"))} />
    </Page>
  );
}
