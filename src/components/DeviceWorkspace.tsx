import { Activity, Archive, ArchiveRestore, Check, Copy, EllipsisVertical, ExternalLink, GitMerge, Pencil, Plus, SquareTerminal, Star, Stethoscope, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import { call } from "@/lib/api";
import { ago, CATEGORY_LABELS, dateTime, deviceName, monitorTarget, ms, percent, primaryIp } from "@/lib/format";
import { newMonitor } from "@/lib/monitors";
import type { Bucket, Certainty, Device, DevicePatch, Monitor, MonitorInput, NetEvent } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt, useApp } from "@/store";
import { TimeChart, Timeline } from "./charts";
import { CertaintyBadge, Confirm, Empty, Facts, HiddenMac, macHidden, Note, Result, Status, Table, td, useNow } from "./common";
import { CUSTOM_ICONS, DeviceIcon } from "./DeviceIcon";
import { EventList } from "./EventList";
import { MonitorDetail } from "./MonitorDetail";
import { MonitorDialog } from "./MonitorDialog";
import { Badge, Button, Dialog, Field, IconButton, Input, Menu, Select, Tabs, TabsContent, TabsList, Textarea } from "./ui";

export const SOURCE_LABELS: Record<string, string> = {
  local: "this computer",
  icmp: "ping reply",
  tcp: "TCP answer",
  arp: "ARP table",
  ndp: "IPv6 neighbor table",
  mdns: "Bonjour / mDNS",
  ssdp: "SSDP / UPnP",
  dns: "local DNS",
  router: "router integration",
  manual: "added by you",
};

export const updateDevice = (id: string, patch: DevicePatch, done?: string) => attempt(() => call("device_update", { id, patch }), done);

export function deviceSummary(d: Device) {
  return [
    ["Name", deviceName(d)],
    ["Host name", d.hostname],
    ["IP addresses", d.addresses.filter((a) => a.current).map((a) => a.ip).join(", ")],
    ["MAC address", d.mac],
    ["Manufacturer", d.vendor],
    ["Model", d.model],
    ["Type", CATEGORY_LABELS[d.category]],
    ["Status", d.status],
    ["Last seen", d.lastSeen ? new Date(d.lastSeen).toISOString() : null],
  ]
    .filter(([, v]) => v)
    .map(([k, v]) => `${k}: ${v}`)
    .join("\n");
}

const copy = (text: string, what: string) => attempt(() => navigator.clipboard.writeText(text), `${what} copied`);

function Value({ text, certainty, evidence }: { text: string; certainty: Certainty; evidence?: string }) {
  return (
    <span className="inline-flex flex-wrap items-center gap-2">
      {text}
      <CertaintyBadge value={certainty} evidence={evidence} />
    </span>
  );
}

function EditDialog({ device: d, onClose }: { device: Device; onClose: () => void }) {
  const groups = useApp((s) => s.groups);
  const [form, setForm] = useState({ name: d.name, category: d.category, icon: d.icon, groupId: d.groupId, tags: d.tags.join(", "), webUrl: d.webUrl ?? "", sshPort: d.sshPort ? String(d.sshPort) : "", notify: d.notify });
  const [newGroup, setNewGroup] = useState("");
  const [busy, setBusy] = useState(false);
  const set = (p: Partial<typeof form>) => setForm((f) => ({ ...f, ...p }));
  const port = form.sshPort === "" ? null : Number(form.sshPort);
  const badPort = port !== null && !(Number.isInteger(port) && port > 0 && port < 65536);

  const save = async () => {
    setBusy(true);
    const ok = await attempt(async () => {
      const groupId = form.groupId === "new" ? await call<string>("group_save", { id: null, name: newGroup, collapsed: false }) : form.groupId;
      // Send only real changes: setting the type by hand marks it as confirmed.
      const patch: DevicePatch = { name: form.name.trim(), icon: form.icon, groupId, tags: form.tags.split(",").map((t) => t.trim()).filter(Boolean), webUrl: form.webUrl.trim() || null, sshPort: port, notify: form.notify };
      if (form.category !== d.category) patch.category = form.category;
      await call("device_update", { id: d.id, patch });
    }, "Device saved");
    setBusy(false);
    if (ok) onClose();
  };

  return (
    <Dialog
      open
      wide
      title="Edit device"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" busy={busy} disabled={badPort || (form.groupId === "new" && !newGroup.trim())} onClick={() => void save()}>
            Save device
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-3">
        <Field label="Name" hint={d.hostname ? `Leave empty to use ${d.hostname}` : undefined}>
          <Input autoFocus value={form.name} maxLength={120} placeholder={d.hostname ?? ""} onChange={(e) => set({ name: e.target.value })} />
        </Field>
        <Field label="Type">
          <Select label="Type" value={form.category} options={Object.entries(CATEGORY_LABELS).map(([value, label]) => ({ value, label }))} onChange={(category) => set({ category })} />
        </Field>
        <Field label="Group">
          <Select label="Group" value={form.groupId ?? ""} options={[{ value: "", label: "No group" }, ...groups.map((g) => ({ value: g.id, label: g.name })), { value: "new", label: "New group…" }]} onChange={(g) => set({ groupId: g || null })} />
        </Field>
        {form.groupId === "new" ? (
          <Field label="New group name">
            <Input value={newGroup} maxLength={60} onChange={(e) => setNewGroup(e.target.value)} />
          </Field>
        ) : (
          <Field label="Notifications">
            <Select
              label="Notifications"
              value={form.notify}
              options={[
                { value: "default", label: "Follow the general settings" },
                { value: "always", label: "Always notify" },
                { value: "muted", label: "Never notify" },
              ]}
              onChange={(v) => set({ notify: v as Device["notify"] })}
            />
          </Field>
        )}
        <Field label="Tags" hint="Separate tags with commas" className="col-span-2">
          <Input value={form.tags} onChange={(e) => set({ tags: e.target.value })} />
        </Field>
        <Field label="Web interface address">
          <Input value={form.webUrl} placeholder={`http://${primaryIp(d) ?? "address"}`} onChange={(e) => set({ webUrl: e.target.value })} />
        </Field>
        <Field label="SSH port" error={badPort ? "Enter a port between 1 and 65535" : null}>
          <Input value={form.sshPort} placeholder="22" inputMode="numeric" aria-invalid={badPort} onChange={(e) => set({ sshPort: e.target.value })} />
        </Field>
        <fieldset className="col-span-2">
          <legend className="mb-1 text-xs font-medium text-muted">Icon</legend>
          <div className="flex flex-wrap gap-1">
            <button type="button" aria-pressed={!form.icon} onClick={() => set({ icon: null })} className={cn("h-7 rounded border border-border px-2 text-xs", !form.icon && "border-accent bg-raised")}>
              Match type
            </button>
            {Object.keys(CUSTOM_ICONS).map((i) => (
              <button key={i} type="button" title={i} aria-label={i} aria-pressed={form.icon === i} onClick={() => set({ icon: i })} className={cn("flex size-7 items-center justify-center rounded border border-border hover:bg-raised", form.icon === i && "border-accent bg-raised")}>
                <DeviceIcon category="unknown" icon={i} />
              </button>
            ))}
          </div>
        </fieldset>
      </div>
    </Dialog>
  );
}

function MergeDialog({ device, onClose }: { device: Device; onClose: () => void }) {
  const { devices, select } = useApp();
  const [into, setInto] = useState("");
  return (
    <Dialog
      open
      title="Merge into another device"
      description="Use this when one device appears twice, for example after it changed its address."
      onClose={onClose}
      footer={
        <Button
          variant="primary"
          disabled={!into}
          onClick={async () => {
            if (await attempt(() => call("device_merge", { into, from: device.id }), "Devices merged")) {
              select(into);
              onClose();
            }
          }}
        >
          Merge devices
        </Button>
      }
    >
      <Field label={`Keep this device, and move the history of “${deviceName(device)}” to it`}>
        <Select label="Device to keep" value={into} onChange={setInto} options={[{ value: "", label: "Choose a device" }, ...(devices ?? []).filter((d) => d.id !== device.id).map((d) => ({ value: d.id, label: `${deviceName(d)} (${primaryIp(d) ?? "no address"})` }))]} />
      </Field>
      <p className="mt-3 text-xs text-muted">Merging cannot be undone.</p>
    </Dialog>
  );
}

const HOURS = [
  { value: "24", label: "Last 24 hours" },
  { value: "168", label: "Last 7 days" },
  { value: "336", label: "Last 14 days" },
];

function Reachability({ device }: { device: Device }) {
  const [hours, setHours] = useState("24");
  const now = useNow();
  const q = useQuery<{ ts: number; status: string; ms: number | null }[]>("device_reach", { id: device.id, hours: Number(hours) }, { events: ["devices"] });
  const buckets = useMemo<Bucket[]>(() => (q.data ?? []).map((r) => ({ ts: r.ts, total: 1, ok: r.status === "online" ? 1 : 0, avgMs: r.ms, minMs: r.ms, maxMs: r.ms })), [q.data]);
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between">
        <h3 className="text-xs font-semibold">Reachability from scans</h3>
        <Select label="Period" value={hours} options={HOURS} onChange={setHours} />
      </div>
      <Result query={q}>
        {(rows) => (
          <>
            <Timeline buckets={buckets} hours={Number(hours)} now={now} />
            <TimeChart label="Response time" rows={rows.map((r) => ({ ts: r.ts, ms: r.ms }))} series={[{ key: "ms", label: "Response", slot: 1 }]} format={ms} height={150} />
          </>
        )}
      </Result>
      <p className="text-xs text-faint">A phone or laptop that sleeps also shows as not answering. That is not the same as a fault.</p>
    </div>
  );
}

function Notes({ device }: { device: Device }) {
  const [text, setText] = useState(device.notes);
  const [busy, setBusy] = useState(false);
  return (
    <div className="flex h-full flex-col gap-2">
      <Textarea aria-label="Notes" className="min-h-60 flex-1" maxLength={20000} placeholder="Location, purchase date, configuration notes" value={text} onChange={(e) => setText(e.target.value)} />
      <div className="flex items-center justify-end gap-2">
        {text !== device.notes && <span className="text-xs text-muted">Unsaved changes</span>}
        <Button
          variant="primary"
          busy={busy}
          disabled={text === device.notes}
          onClick={async () => {
            setBusy(true);
            await updateDevice(device.id, { notes: text }, "Notes saved");
            setBusy(false);
          }}
        >
          Save notes
        </Button>
      </div>
    </div>
  );
}

const SERVICE_SOURCE: Record<string, string> = { mdns: "Advertised over Bonjour", ssdp: "Advertised over UPnP", port_check: "Found open by a port check" };

export function DeviceActions({ device: d }: { device: Device }) {
  const { openDiag, select } = useApp();
  const [dialog, setDialog] = useState<"" | "edit" | "merge" | "delete">("");
  const ip = primaryIp(d);
  return (
    <>
      <IconButton label={d.favorite ? "Remove from favorites" : "Add to favorites"} aria-pressed={d.favorite} onClick={() => void updateDevice(d.id, { favorite: !d.favorite })}>
        <Star className={d.favorite ? "fill-warn text-warn" : ""} />
      </IconButton>
      <IconButton label="Ping" disabled={!ip} onClick={() => ip && openDiag("ping", ip)}>
        <Activity />
      </IconButton>
      <IconButton label="Open SSH in a terminal" disabled={!ip} onClick={() => void attempt(() => call("device_open_ssh", { id: d.id }))}>
        <SquareTerminal />
      </IconButton>
      <IconButton label={d.webUrl ? `Open ${d.webUrl}` : "Set a web address to open it here"} onClick={() => (d.webUrl ? void attempt(() => call("device_open_web", { id: d.id })) : setDialog("edit"))}>
        <ExternalLink />
      </IconButton>
      <IconButton label="Edit" onClick={() => setDialog("edit")}>
        <Pencil />
      </IconButton>
      <Menu
        trigger={
          <Button variant="ghost" size="icon" aria-label="More actions">
            <EllipsisVertical />
          </Button>
        }
        items={[
          { label: "Copy network information", icon: <Copy />, onSelect: () => void copy(deviceSummary(d), "Network information") },
          { label: "Trace route", icon: <Stethoscope />, disabled: !ip, onSelect: () => ip && openDiag("trace", ip) },
          { label: "Check open ports", icon: <Stethoscope />, disabled: !ip, onSelect: () => ip && openDiag("ports", ip) },
          { label: "Merge into another device", icon: <GitMerge />, onSelect: () => setDialog("merge"), separated: true },
          { label: d.archived ? "Restore from archive" : "Archive", icon: d.archived ? <ArchiveRestore /> : <Archive />, onSelect: () => void updateDevice(d.id, { archived: !d.archived }, d.archived ? "Device restored" : "Device archived") },
          { label: "Delete", icon: <Trash2 />, danger: true, onSelect: () => setDialog("delete") },
        ]}
      />
      {dialog === "edit" && <EditDialog device={d} onClose={() => setDialog("")} />}
      {dialog === "merge" && <MergeDialog device={d} onClose={() => setDialog("")} />}
      <Confirm
        open={dialog === "delete"}
        title="Delete device"
        action="Delete device"
        body={`This deletes “${deviceName(d)}” with its notes, history and monitors. If it is still on the network, the next scan adds it again as a new device. Archive it to hide it for good.`}
        onClose={() => setDialog("")}
        onConfirm={async () => {
          if (await attempt(() => call("device_delete", { id: d.id }), "Device deleted")) select(null);
        }}
      />
    </>
  );
}

export function DeviceWorkspace({ device: d }: { device: Device }) {
  const { monitors, settings, groups, info, net, openDiag } = useApp();
  const now = useNow();
  const [adding, setAdding] = useState<MonitorInput | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [removing, setRemoving] = useState<Monitor | null>(null);
  const events = useQuery<NetEvent[]>("events_list", { query: { deviceId: d.id, limit: 100, search: "" } }, { events: ["events"] });
  const mine = monitors?.filter((m) => m.deviceId === d.id) ?? [];
  const shown = mine.find((m) => m.id === open) ?? mine[0];
  const macMissing = macHidden(d, info?.macHidden) ? <HiddenMac /> : null;
  const add = (preset: string, port?: number) => {
    if (!settings) return;
    const m = newMonitor(settings, preset, primaryIp(d) ?? "", d.id, deviceName(d));
    setAdding(port ? { ...m, port, name: `${deviceName(d)} port ${port}` } : m);
  };
  const addButton = (
    <Button size="sm" onClick={() => add("ping")}>
      <Plus />
      Add monitor
    </Button>
  );

  return (
    <Tabs defaultValue="overview" className="flex h-full flex-col">
      <TabsList
        items={[
          { value: "overview", label: "Overview" },
          { value: "network", label: "Network" },
          { value: "monitoring", label: "Monitoring", count: mine.length },
          { value: "services", label: "Services", count: d.services.length },
          { value: "history", label: "History" },
          { value: "notes", label: "Notes" },
        ]}
      />
      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        <TabsContent value="overview" className="flex flex-col gap-4">
          {!d.recognized && (
            <div className="flex items-center gap-3 rounded border border-warn/50 px-3 py-2">
              <span className="flex-1">You have not marked this device as recognized.</span>
              <Button size="sm" onClick={() => void updateDevice(d.id, { recognized: true }, "Device recognized")}>
                <Check />I recognize it
              </Button>
            </div>
          )}
          <Facts
            rows={[
              ["Status", <Status key="s" value={d.status} />],
              ["Type", <Value key="t" text={CATEGORY_LABELS[d.category] ?? d.category} certainty={d.categoryCertainty} evidence={d.categoryEvidence} />],
              ["IP address", primaryIp(d)],
              ["Host name", d.hostname, "The device did not announce a name, and local DNS has none"],
              ["MAC address", d.mac ? <span className="font-mono">{d.mac}</span> : macMissing, "No neighbor entry was seen for this device"],
              ["Manufacturer", d.vendor, d.macRandomized ? "This is a private, randomized address, which carries no manufacturer" : "The manufacturer comes from the MAC address"],
              ["Model", d.model, "The device does not publish a model"],
              ["Operating system", d.os ? <Value key="o" text={d.os} certainty={d.osCertainty} /> : null, "Nothing the device publishes identifies its operating system"],
              ["Response time", d.lastLatencyMs === null ? null : ms(d.lastLatencyMs), "The device has not answered a timed check"],
              ["Group", groups.find((g) => g.id === d.groupId)?.name ?? "None"],
              ["Tags", d.tags.length ? <span key="g" className="flex flex-wrap gap-1">{d.tags.map((t) => <Badge key={t}>{t}</Badge>)}</span> : "None"],
              ["First seen", dateTime(d.firstSeen)],
              ["Last seen", d.lastSeen ? `${dateTime(d.lastSeen)} (${ago(d.lastSeen, now)})` : null, "Added by hand and not seen on the network yet"],
            ]}
          />
          <Reachability device={d} />
        </TabsContent>

        <TabsContent value="network" className="flex flex-col gap-4">
          <div>
            <h3 className="mb-1 text-xs font-semibold">Addresses</h3>
            {d.addresses.length ? (
              <Table head={["Address", "State", "First seen", "Last seen"]}>
                {d.addresses.map((a) => (
                  <tr key={a.ip}>
                    <td className={cn(td, "selectable font-mono")}>{a.ip}</td>
                    <td className={td}>{a.current ? "Current" : "Earlier"}</td>
                    <td className={td}>{dateTime(a.firstSeen)}</td>
                    <td className={td}>{dateTime(a.lastSeen)}</td>
                  </tr>
                ))}
              </Table>
            ) : (
              <Empty title="No address known" />
            )}
          </div>
          <Facts
            rows={[
              ["MAC address", d.mac ? <span className="font-mono">{d.mac}</span> : macMissing, "No neighbor entry was seen for this device"],
              d.mac !== null && ["MAC address kind", d.macRandomized ? "Private, randomized by the device" : "Assigned by the manufacturer"],
              ["Network", net?.network?.name],
              ["Seen through interface", d.iface, "Not recorded"],
              ["Role", d.isSelf ? "This computer" : d.isGateway ? "Gateway of this network" : "Network device"],
              ["Seen by", d.sources.map((s) => SOURCE_LABELS[s] ?? s).join(", ")],
            ]}
          />
          <div className="flex flex-wrap gap-2">
            <Button onClick={() => void copy(deviceSummary(d), "Network information")}>
              <Copy />
              Copy network information
            </Button>
            <Button disabled={!primaryIp(d)} onClick={() => openDiag("trace", primaryIp(d) ?? "")}>
              Trace route
            </Button>
          </div>
        </TabsContent>

        <TabsContent value="monitoring" className="flex flex-col gap-3">
          {mine.length === 0 ? (
            <Empty icon={Activity} title="This device is not monitored" action={addButton}>
              Scans show whether it was present. A monitor checks it on its own schedule and records outages.
            </Empty>
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-1.5">
                {mine.map((m) => (
                  <button key={m.id} type="button" aria-pressed={shown?.id === m.id} onClick={() => setOpen(m.id)} className={cn("flex h-7 items-center gap-2 rounded border border-border px-2 hover:bg-raised", shown?.id === m.id && "border-strong bg-raised")}>
                    <Status value={m.enabled ? m.status : "paused"} iconOnly />
                    {m.name}
                    <span className="text-faint">{percent(m.uptime24h)}</span>
                  </button>
                ))}
                {addButton}
              </div>
              {shown && settings && <MonitorDetail key={shown.id} monitor={shown} warnDays={settings.certWarnDays} />}
            </>
          )}
        </TabsContent>

        <TabsContent value="services" className="flex flex-col gap-3">
          {d.services.length ? (
            <Table head={["Service", "Port", "How it was found", "Last seen", ""]}>
              {d.services.map((s) => (
                <tr key={`${s.source}${s.name}${s.port}`}>
                  <td className={td} title={s.detail}>
                    {s.name}
                  </td>
                  <td className={td}>{s.port || "n/a"}</td>
                  <td className={cn(td, "text-muted")}>{SERVICE_SOURCE[s.source] ?? s.source}</td>
                  <td className={cn(td, "text-muted")}>{ago(s.lastSeen, now)}</td>
                  <td className={cn(td, "text-right")}>
                    {mine.some((m) => m.port === s.port) ? (
                      <Badge>Monitored</Badge>
                    ) : (
                      <Button size="sm" disabled={!s.port} onClick={() => add("tcp", s.port)}>
                        Monitor
                      </Button>
                    )}
                  </td>
                </tr>
              ))}
            </Table>
          ) : (
            <Empty title="No services known">The device advertises none. Check its ports to find services that do not announce themselves.</Empty>
          )}
          {mine.length > 0 && (
            <div>
              <h3 className="mb-1 text-xs font-semibold">Monitored services</h3>
              <Table head={["Status", "Name", "Target", "Response", ""]}>
                {mine.map((m) => (
                  <tr key={m.id}>
                    <td className={td}>
                      <Status value={m.enabled ? m.status : "paused"} />
                    </td>
                    <td className={td}>{m.name}</td>
                    <td className={cn(td, "text-muted")}>{monitorTarget(m)}</td>
                    <td className={td}>{ms(m.lastMs)}</td>
                    <td className={cn(td, "text-right")}>
                      <IconButton label={`Edit ${m.name}`} onClick={() => setAdding(m)}>
                        <Pencil />
                      </IconButton>
                      <IconButton label={`Remove ${m.name}`} onClick={() => setRemoving(m)}>
                        <Trash2 />
                      </IconButton>
                    </td>
                  </tr>
                ))}
              </Table>
            </div>
          )}
          <div className="flex gap-2">
            <Button disabled={!primaryIp(d)} onClick={() => openDiag("ports", primaryIp(d) ?? "")}>
              Check open ports
            </Button>
            <Button onClick={() => add("tcp")}>Add monitored service</Button>
          </div>
          <Note>Names come from what the device advertises, or from the usual use of a port number. BakuNet does not connect to a service to identify it.</Note>
        </TabsContent>

        <TabsContent value="history">
          <Result query={events} empty={<Empty title="No events for this device yet" />}>
            {(rows) => <EventList events={rows} />}
          </Result>
        </TabsContent>
        <TabsContent value="notes" className="h-full">
          <Notes device={d} />
        </TabsContent>
      </div>
      {adding && <MonitorDialog initial={adding} onClose={() => setAdding(null)} />}
      <Confirm open={removing !== null} title="Remove monitored service" action="Remove monitor" body={`This deletes “${removing?.name}” with its check history and outages.`} onClose={() => setRemoving(null)} onConfirm={() => attempt(() => call("monitor_delete", { id: removing?.id }), "Monitor removed")} />
    </Tabs>
  );
}
