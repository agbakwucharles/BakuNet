import { Activity, Pencil, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { MonitorDialog } from "@/components/MonitorDialog";
import { MonitorDetail, Outages, RANGES } from "@/components/MonitorDetail";
import { SplitView } from "@/components/SplitView";
import { Confirm, Empty, Loading, Page, Result, Stat, Status, Table, td, useNow } from "@/components/common";
import { Button, IconButton, Input, Select, Switch, Tabs, TabsContent, TabsList } from "@/components/ui";
import { call } from "@/lib/api";
import { ago, monitorTarget, ms, percent } from "@/lib/format";
import { newMonitor, PRESETS } from "@/lib/monitors";
import type { Monitor, MonitorInput, Outage } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt, useApp } from "@/store";

function OutageHistory() {
  const [hours, setHours] = useState("168");
  const now = useNow();
  const q = useQuery<Outage[]>("outages_list", { monitorId: null, hours: Number(hours) }, { events: ["monitors", "connectivity"] });
  return (
    <div className="flex h-full flex-col gap-2 overflow-y-auto p-4">
      <div>
        <Select label="Period" value={hours} options={RANGES} onChange={setHours} />
      </div>
      <Result query={q}>{(rows) => <Outages rows={rows} now={now} showLabel />}</Result>
    </div>
  );
}

const typeLabel = (m: Monitor) => PRESETS.find((p) => p.id === m.options.preset)?.label ?? { icmp: "Ping", http: "Website", dns: "DNS", tcp: "TCP" }[m.kind];

export default function Monitoring() {
  const { monitors, settings, net } = useApp();
  const [editing, setEditing] = useState<MonitorInput | null>(null);
  const [removing, setRemoving] = useState<Monitor | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState("");
  const now = useNow();
  if (!monitors || !settings) return <Loading />;

  const current = monitors.find((m) => m.id === selected);
  const on = monitors.filter((m) => m.enabled);
  const count = (s: Monitor["status"]) => on.filter((m) => m.status === s).length;
  const shown = monitors
    .filter((m) => `${m.name} ${monitorTarget(m)}`.toLowerCase().includes(search.toLowerCase()) && (!status || (status === "paused" ? !m.enabled : m.enabled && m.status === status)))
    .sort((a, b) => Number(b.enabled) - Number(a.enabled) || "down degraded pending up".split(" ").indexOf(a.status) - "down degraded pending up".split(" ").indexOf(b.status) || a.name.localeCompare(b.name));
  const add = () => setEditing(newMonitor(settings, "ping"));
  // A monitor of a LAN address means nothing on somebody else's network.
  const away = (m: Monitor) => m.networkId !== null && m.networkId !== net?.network?.id;

  const list = (
    <div className="flex h-full flex-col">
      <div className="grid grid-cols-5 gap-4 border-b px-4 py-2.5">
        <Stat label="Up" value={count("up")} />
        <Stat label="Degraded" value={count("degraded")} />
        <Stat label="Down" value={count("down")} />
        <Stat label="Waiting" value={count("pending")} />
        <Stat label="Paused" value={monitors.length - on.length} />
      </div>
      <div className="flex gap-2 border-b px-4 py-2">
        <Input placeholder="Filter monitors" aria-label="Filter monitors" value={search} onChange={(e) => setSearch(e.target.value)} className="max-w-60" />
        <Select
          label="Status"
          value={status}
          onChange={setStatus}
          options={[
            { value: "", label: "Any status" },
            { value: "up", label: "Up" },
            { value: "degraded", label: "Degraded" },
            { value: "down", label: "Down" },
            { value: "pending", label: "Waiting" },
            { value: "paused", label: "Paused" },
          ]}
        />
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-2">
        <Table head={["Status", "Name", ...(current ? [] : ["Type", "Target"]), "Response", "24 h", ...(current ? [] : ["30 d", "Checked"]), "On", ""]}>
          {shown.map((m) => (
            <tr key={m.id} className={cn("hover:bg-raised/50", selected === m.id && "bg-raised")}>
              <td className={td}>{away(m) && m.enabled ? <Status value="paused" label="Other network" /> : <Status value={m.enabled ? m.status : "paused"} />}</td>
              <td className={td}>
                <button type="button" className="max-w-52 truncate font-medium hover:underline" onClick={() => setSelected(selected === m.id ? null : m.id)}>
                  {m.name}
                </button>
              </td>
              {!current && (
                <>
                  <td className={cn(td, "text-muted")}>{typeLabel(m)}</td>
                  <td className={cn(td, "max-w-56 truncate text-muted")}>{monitorTarget(m)}</td>
                </>
              )}
              <td className={td}>{ms(m.lastMs)}</td>
              <td className={td}>{percent(m.uptime24h)}</td>
              {!current && (
                <>
                  <td className={td}>{percent(m.uptime30d)}</td>
                  <td className={cn(td, "text-muted")}>{ago(m.lastCheck, now)}</td>
                </>
              )}
              <td className={td}>
                <Switch label={`Monitor ${m.name}`} checked={m.enabled} onCheckedChange={(enabled) => void attempt(() => call("monitor_toggle", { id: m.id, enabled }))} />
              </td>
              <td className={cn(td, "text-right")}>
                <IconButton label="Edit" onClick={() => setEditing(m)}>
                  <Pencil />
                </IconButton>
                <IconButton label="Delete" onClick={() => setRemoving(m)}>
                  <Trash2 />
                </IconButton>
              </td>
            </tr>
          ))}
        </Table>
        {shown.length === 0 && <Empty title="No monitors match this filter" />}
      </div>
    </div>
  );

  return (
    <Page
      flush
      title="Monitoring"
      actions={
        <Button variant="primary" onClick={add}>
          <Plus />
          Add monitor
        </Button>
      }
    >
      <Tabs defaultValue="monitors" className="flex min-h-0 flex-1 flex-col">
        <TabsList items={[{ value: "monitors", label: "Monitors", count: monitors.length }, { value: "outages", label: "Outage history" }]} />
        <TabsContent value="monitors" className="min-h-0 flex-1">
          {monitors.length === 0 ? (
            <Empty
              icon={Activity}
              title="Nothing is monitored yet"
              action={
                <Button variant="primary" onClick={add}>
                  Add monitor
                </Button>
              }
            >
              Add a device, website, DNS server or TCP service. BakuNet checks it on a schedule while the app is open.
            </Empty>
          ) : (
            <SplitView id="monitoring" side={current && <MonitorDetail key={current.id} monitor={current} warnDays={settings.certWarnDays} />} title={current?.name ?? ""} onClose={() => setSelected(null)}>
              {list}
            </SplitView>
          )}
        </TabsContent>
        <TabsContent value="outages" className="min-h-0 flex-1">
          <OutageHistory />
        </TabsContent>
      </Tabs>
      {editing && <MonitorDialog initial={editing} onClose={() => setEditing(null)} />}
      <Confirm
        open={removing !== null}
        title="Delete monitor"
        action="Delete monitor"
        body={`This deletes “${removing?.name}” with its check history and outages. This cannot be undone.`}
        onClose={() => setRemoving(null)}
        onConfirm={() => attempt(() => call("monitor_delete", { id: removing?.id }), "Monitor deleted")}
      />
    </Page>
  );
}
