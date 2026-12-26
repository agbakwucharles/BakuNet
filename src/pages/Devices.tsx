import { ArrowDown, ArrowUp, CheckCheck, FolderCog, MonitorSmartphone, Plus, Star, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import { DeviceActions, DeviceWorkspace, updateDevice } from "@/components/DeviceWorkspace";
import { DeviceIcon } from "@/components/DeviceIcon";
import { DiscoveryButton } from "@/components/Shell";
import { SplitView } from "@/components/SplitView";
import { Confirm, Empty, HiddenMac, Loading, macHidden, Page, Status, td, th, useNow } from "@/components/common";
import { Badge, Button, Dialog, Field, IconButton, Input, Select, Textarea } from "@/components/ui";
import { call } from "@/lib/api";
import { filterDevices, NO_FILTER, sortDevices, type Filter, type SortKey } from "@/lib/devices";
import { ago, CATEGORY_LABELS, dateTime, deviceName, ms, primaryIp, STATUS_LABELS } from "@/lib/format";
import type { Device, Group } from "@/lib/types";
import { cn } from "@/lib/utils";
import { attempt, useApp } from "@/store";

function AddDevice({ onClose }: { onClose: () => void }) {
  const select = useApp((s) => s.select);
  const [f, setF] = useState({ name: "", ip: "", mac: "", category: "unknown", notes: "" });
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      open
      title="Add device"
      description="For equipment that does not answer scans, such as a passive switch."
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            busy={busy}
            disabled={!f.name.trim()}
            onClick={async () => {
              setBusy(true);
              const ok = await attempt(async () => select((await call<Device>("device_add", { device: { ...f, ip: f.ip.trim() || null, mac: f.mac.trim() || null } })).id), "Device added");
              setBusy(false);
              if (ok) onClose();
            }}
          >
            Add device
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label="Name">
          <Input autoFocus value={f.name} maxLength={120} onChange={(e) => setF({ ...f, name: e.target.value })} />
        </Field>
        <Field label="Type">
          <Select label="Type" value={f.category} options={Object.entries(CATEGORY_LABELS).map(([value, label]) => ({ value, label }))} onChange={(category) => setF({ ...f, category })} />
        </Field>
        <Field label="IP address" hint="Optional">
          <Input value={f.ip} onChange={(e) => setF({ ...f, ip: e.target.value })} />
        </Field>
        <Field label="MAC address" hint="Optional">
          <Input value={f.mac} onChange={(e) => setF({ ...f, mac: e.target.value })} />
        </Field>
        <Field label="Notes">
          <Textarea value={f.notes} onChange={(e) => setF({ ...f, notes: e.target.value })} />
        </Field>
      </div>
    </Dialog>
  );
}

function Groups({ onClose }: { onClose: () => void }) {
  const { groups, devices } = useApp();
  const [name, setName] = useState("");
  const [removing, setRemoving] = useState<Group | null>(null);
  const save = (g: Partial<Group>, n: string) => attempt(() => call("group_save", { id: g.id ?? null, name: n, collapsed: g.collapsed ?? false }));
  return (
    <Dialog open title="Device groups" description="Groups also appear as areas on the network map." onClose={onClose}>
      <ul className="flex flex-col gap-1.5">
        {groups.map((g) => (
          <li key={g.id} className="flex items-center gap-2">
            <Input
              aria-label={`Name of group ${g.name}`}
              key={g.name}
              defaultValue={g.name}
              maxLength={60}
              onBlur={(e) => {
                const el = e.currentTarget;
                if (el.value.trim() && el.value !== g.name) void save(g, el.value).then((ok) => !ok && (el.value = g.name));
                else el.value = g.name;
              }}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            />
            <span className="w-20 shrink-0 text-xs text-muted">{devices?.filter((d) => d.groupId === g.id).length ?? 0} devices</span>
            <IconButton label={`Delete ${g.name}`} onClick={() => setRemoving(g)}>
              <Trash2 />
            </IconButton>
          </li>
        ))}
        {groups.length === 0 && <li className="py-2 text-muted">No groups yet.</li>}
      </ul>
      <form
        className="mt-3 flex gap-2 border-t pt-3"
        onSubmit={(e) => {
          e.preventDefault();
          void save({}, name).then((ok) => ok && setName(""));
        }}
      >
        <Input aria-label="New group name" placeholder="New group name" value={name} maxLength={60} onChange={(e) => setName(e.target.value)} />
        <Button type="submit" disabled={!name.trim()}>
          Add group
        </Button>
      </form>
      <Confirm open={removing !== null} title="Delete group" action="Delete group" body={`Devices in “${removing?.name}” stay in the inventory without a group.`} onClose={() => setRemoving(null)} onConfirm={() => attempt(() => call("group_delete", { id: removing?.id }))} />
    </Dialog>
  );
}

/** Columns marked `wide` give way to the detail pane. */
const COLUMNS: [SortKey | null, string, "wide"?][] = [
  [null, ""],
  ["name", "Name"],
  ["status", "Status"],
  ["ip", "IP address"],
  [null, "MAC address", "wide"],
  ["vendor", "Manufacturer", "wide"],
  ["category", "Type"],
  ["latency", "Response", "wide"],
  ["firstSeen", "First seen", "wide"],
  ["lastSeen", "Last seen"],
];

export default function Devices() {
  const { devices, selected, select, groups, net, info } = useApp();
  const [filter, setFilter] = useState<Filter>(NO_FILTER);
  const [sort, setSort] = useState<{ key: SortKey; desc: boolean }>({ key: "ip", desc: false });
  const [dialog, setDialog] = useState<"" | "add" | "groups" | "recognize">("");
  const now = useNow();
  const shown = useMemo(() => sortDevices(filterDevices(devices ?? [], filter), sort.key, sort.desc), [devices, filter, sort]);
  const tags = useMemo(() => [...new Set(devices?.flatMap((d) => d.tags))].sort(), [devices]);
  if (!devices) return <Loading />;
  const current = devices.find((d) => d.id === selected);
  const set = (p: Partial<Filter>) => setFilter((f) => ({ ...f, ...p }));
  const active = devices.filter((d) => !d.archived);
  const unrecognized = active.filter((d) => !d.recognized).length;

  const list = (
    <div className="flex h-full flex-col">
      <div className="flex flex-wrap gap-2 border-b px-4 py-2">
        <Input type="search" placeholder="Search devices" aria-label="Search devices" value={filter.search} onChange={(e) => set({ search: e.target.value })} className="w-64" />
        <Select
          label="Show"
          value={filter.show}
          onChange={(show) => set({ show: show as Filter["show"] })}
          options={[
            { value: "active", label: `All devices (${active.length})` },
            { value: "unrecognized", label: `Unrecognized (${unrecognized})` },
            { value: "favorites", label: `Favorites (${active.filter((d) => d.favorite).length})` },
            { value: "archived", label: `Archived (${devices.length - active.length})` },
          ]}
        />
        <Select label="Status" value={filter.status} onChange={(status) => set({ status })} options={[{ value: "", label: "Any status" }, ...Object.entries(STATUS_LABELS).map(([value, label]) => ({ value, label }))]} />
        <Select label="Type" value={filter.category} onChange={(category) => set({ category })} options={[{ value: "", label: "Any type" }, ...Object.entries(CATEGORY_LABELS).map(([value, label]) => ({ value, label }))]} />
        {groups.length > 0 && <Select label="Group" value={filter.group} onChange={(group) => set({ group })} options={[{ value: "", label: "Any group" }, { value: "none", label: "No group" }, ...groups.map((g) => ({ value: g.id, label: g.name }))]} />}
        {tags.length > 0 && <Select label="Tag" value={filter.tag} onChange={(tag) => set({ tag })} options={[{ value: "", label: "Any tag" }, ...tags.map((t) => ({ value: t, label: t }))]} />}
      </div>
      {devices.length === 0 ? (
        <Empty icon={MonitorSmartphone} title="No devices yet" action={<DiscoveryButton />}>
          {net?.network ? "Scan the network to find devices, or add one by hand." : "Connect to a network to find devices."}
        </Empty>
      ) : shown.length === 0 ? (
        <Empty title="No devices match these filters" action={<Button onClick={() => setFilter(NO_FILTER)}>Clear filters</Button>} />
      ) : (
        <div className="min-h-0 flex-1 overflow-auto">
          <table className="w-full border-collapse tabular-nums">
            <thead className="sticky top-0 z-10 bg-surface shadow-[0_1px_0_var(--border)]">
              <tr>
                {COLUMNS.filter((c) => !(current && c[2])).map(([key, label], i) => (
                  <th key={i} scope="col" className={cn(th, i === 0 && "w-8 pl-4")} aria-sort={key && sort.key === key ? (sort.desc ? "descending" : "ascending") : undefined}>
                    {key ? (
                      <button type="button" className="flex items-center gap-1 hover:text-foreground" onClick={() => setSort((s) => ({ key, desc: s.key === key && !s.desc }))}>
                        {label}
                        {sort.key === key && (sort.desc ? <ArrowDown className="size-3" aria-hidden /> : <ArrowUp className="size-3" aria-hidden />)}
                      </button>
                    ) : (
                      label || <span className="sr-only">Favorite</span>
                    )}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {shown.map((d) => (
                <tr key={d.id} onClick={() => select(d.id === selected ? null : d.id)} className={cn("border-b hover:bg-raised/50", d.id === selected && "bg-raised")}>
                  <td className={cn(td, "pl-4")}>
                    <button
                      type="button"
                      aria-label={`${d.favorite ? "Remove" : "Add"} ${deviceName(d)} ${d.favorite ? "from" : "to"} favorites`}
                      aria-pressed={d.favorite}
                      onClick={(e) => {
                        e.stopPropagation();
                        void updateDevice(d.id, { favorite: !d.favorite });
                      }}
                    >
                      <Star className={cn("size-3.5", d.favorite ? "fill-warn text-warn" : "text-strong hover:text-muted")} />
                    </button>
                  </td>
                  <td className={cn(td, "max-w-64")}>
                    <span className="flex items-center gap-2">
                      <DeviceIcon category={d.category} icon={d.icon} className="size-4 shrink-0 text-muted" />
                      <button
                        type="button"
                        className="truncate font-medium"
                        aria-expanded={d.id === selected}
                        onClick={(e) => {
                          e.stopPropagation();
                          select(d.id === selected ? null : d.id);
                        }}
                      >
                        {deviceName(d)}
                      </button>
                      {d.isSelf && <Badge>This computer</Badge>}
                      {!d.recognized && <Badge tone="warn">Unrecognized</Badge>}
                    </span>
                  </td>
                  <td className={td}>
                    <Status value={d.status} />
                  </td>
                  <td className={cn(td, "selectable font-mono text-xs")}>{primaryIp(d) ?? "n/a"}</td>
                  {!current && (
                    <>
                  <td className={cn(td, "selectable font-mono text-xs text-muted")}>{d.mac ?? (macHidden(d, info?.macHidden) ? <HiddenMac /> : "n/a")}</td>
                  <td className={cn(td, "max-w-44 truncate text-muted")} title={d.vendor ?? undefined}>
                    {d.vendor ?? (d.macRandomized ? "Private address" : "n/a")}
                  </td>
                    </>
                  )}
                  <td className={cn(td, "text-muted")} title={d.categoryEvidence}>
                    {CATEGORY_LABELS[d.category]}
                    {d.categoryCertainty === "inferred" && <span className="text-faint"> (inferred)</span>}
                  </td>
                  {!current && (
                    <>
                  <td className={td}>{ms(d.lastLatencyMs)}</td>
                  <td className={cn(td, "text-muted")}>{dateTime(d.firstSeen, false)}</td>
                    </>
                  )}
                  <td className={cn(td, "text-muted")}>{ago(d.lastSeen, now)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );

  return (
    <Page
      flush
      title="Devices"
      actions={
        <>
          <DiscoveryButton />
          <Button onClick={() => setDialog("add")} disabled={!net?.network}>
            <Plus />
            Add device
          </Button>
          <Button onClick={() => setDialog("groups")}>
            <FolderCog />
            Groups
          </Button>
          <Button disabled={!unrecognized} onClick={() => setDialog("recognize")}>
            <CheckCheck />
            Recognize all
          </Button>
          <Button onClick={() => void attempt(() => call<string>("report_export", { sections: ["inventory"], format: "csv", days: 30, iface: null }), (p: string) => `Saved to ${p}`)}>Export CSV</Button>
        </>
      }
    >
      <SplitView id="devices" flush title={current ? deviceName(current) : ""} onClose={() => select(null)} actions={current && <DeviceActions key={current.id} device={current} />} side={current && <DeviceWorkspace key={current.id} device={current} />}>
        {list}
      </SplitView>
      {dialog === "add" && <AddDevice onClose={() => setDialog("")} />}
      {dialog === "groups" && <Groups onClose={() => setDialog("")} />}
      <Confirm open={dialog === "recognize"} title="Recognize all devices" action="Recognize all" body={`This marks ${unrecognized} devices on this network as recognized. New devices that appear later are still flagged.`} onClose={() => setDialog("")} onConfirm={() => attempt(() => call("devices_recognize_all"))} />
    </Page>
  );
}
