import { ArrowLeft, ArrowRight, Eye, EyeOff, LayoutGrid } from "lucide-react";
import { useState, type ReactNode } from "react";
import { bucketStep, LatencyChart, TimeChart, Timeline } from "@/components/charts";
import { Empty, Facts, Loading, Missing, Page, Panel, Result, Stat, Status, useNow } from "@/components/common";
import { DeviceIcon } from "@/components/DeviceIcon";
import { EventList } from "@/components/EventList";
import { MapCanvas } from "@/components/MapCanvas";
import { DiscoveryButton } from "@/components/Shell";
import { Button, IconButton } from "@/components/ui";
import { call } from "@/lib/api";
import { ago, bytes, dateTime, deviceName, ifaceLabel, ms, percent, primaryIp, rate } from "@/lib/format";
import type { Bucket, Leg, Monitor, NetEvent, Widget } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt, useApp, type Page as PageId } from "@/store";
import { TRAFFIC } from "./Bandwidth";

const More = ({ page, label }: { page: PageId; label: string }) => {
  const go = useApp((s) => s.go);
  return (
    <Button variant="ghost" size="sm" onClick={() => go(page)}>
      {label}
    </Button>
  );
};

const useDevices = () => useApp((s) => s.devices)?.filter((d) => !d.archived) ?? [];

function Overview() {
  const net = useApp((s) => s.net);
  const devices = useDevices();
  const count = (s: string) => devices.filter((d) => d.status === s).length;
  const i = net?.active;
  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-4 gap-4">
        <Stat label="Devices" value={devices.length} />
        <Stat label="Online" value={count("online")} sub={count("uncertain") ? `${count("uncertain")} not answering` : undefined} />
        <Stat label="Offline" value={count("offline")} />
        <Stat label="Unrecognized" value={devices.filter((d) => !d.recognized).length} />
      </div>
      <Facts
        className="border-t pt-3"
        rows={[
          ["Network", net?.network?.name, "Not connected"],
          ["This computer", i?.ipv4.map((a) => a.ip).join(", ")],
          ["Gateway", i?.gateway],
          ["Subnet", i?.ipv4.map((a) => `${a.netmask} (/${a.prefix})`).join(", ")],
          ["DNS servers", i?.dns.join(", ")],
        ]}
      />
    </div>
  );
}

function Health() {
  const { connectivity: c, settings, updateSettings } = useApp();
  const [pub, setPub] = useState<string | null>(null);
  const now = useNow();
  const row = (name: string, leg: Leg | undefined): [string, ReactNode] => [
    name,
    leg?.ok == null ? (
      <Missing why={leg?.detail || "Not checked yet"} />
    ) : (
      <span className="flex items-center gap-3" title={leg.detail}>
        <Status value={leg.ok ? "up" : "down"} label={leg.ok ? "Working" : "Not working"} />
        <span className="text-muted">{ms(leg.ms)}</span>
      </span>
    ),
  ];
  return (
    <div className="flex h-full flex-col gap-3">
      <Facts
        rows={[
          row("Gateway", c?.gateway),
          row("DNS", c?.dns),
          row("Internet", c?.internet),
          [
            "Public address",
            pub ??
              (settings?.publicIpConsent ? (
                <Button size="sm" onClick={() => void attempt(async () => setPub((await call<{ ip: string }>("public_ip")).ip))}>
                  Look up
                </Button>
              ) : (
                <Missing why="Off. You can allow lookups in Settings, Privacy." />
              )),
          ],
        ]}
      />
      <div className="mt-auto flex items-center justify-between text-xs text-faint">
        {c?.ts ? `Checked ${ago(c.ts, now)}` : "Not checked yet"}
        {!settings?.internetCheck && (
          <Button size="sm" onClick={() => void updateSettings({ internetCheck: true })}>
            Turn on internet checks
          </Button>
        )}
      </div>
    </div>
  );
}

function Traffic() {
  const { net, live, settings } = useApp();
  const cur = net?.active ? live[net.active.name] : undefined;
  if (!cur || !settings) return <Empty title="No traffic measured yet" />;
  const fmt = (v: number | null | undefined) => rate(v, settings.bandwidthUnit);
  const last = cur.samples.at(-1);
  return (
    <div className="flex flex-col gap-3">
      <div className="grid grid-cols-4 gap-4">
        <Stat label="Download" value={fmt(last?.rxBps)} />
        <Stat label="Upload" value={fmt(last?.txBps)} />
        <Stat label="Session received" value={bytes(cur.sessionRx)} />
        <Stat label="Session sent" value={bytes(cur.sessionTx)} />
      </div>
      <TimeChart label={`${net?.active?.label}, this computer only`} rows={cur.samples.map((s) => ({ ts: s.ts, rx: s.rxBps, tx: s.txBps }))} series={TRAFFIC} format={fmt} step={settings.bandwidthIntervalSecs * 1000} height={150} />
    </div>
  );
}

function Availability() {
  const on = useApp((s) => s.settings?.internetCheck);
  const every = useApp((s) => s.settings?.internetIntervalSecs ?? 30);
  const now = useNow();
  const q = useQuery<{ ts: number; gatewayMs: number | null; internetMs: number | null; internetFailed: number | null; gatewayFailed: number | null; total: number }[]>("connectivity_history", { hours: 24 }, { events: ["connectivity"] });
  return (
    <Result query={q} empty={<Empty title="No connectivity history yet" />}>
      {(rows) => {
        const buckets: Bucket[] = rows.flatMap((r) => {
          const failed = on ? r.internetFailed : r.gatewayFailed;
          return failed === null ? [] : [{ ts: r.ts, total: r.total, ok: r.total - failed, avgMs: on ? r.internetMs : r.gatewayMs, minMs: null, maxMs: null }];
        });
        return (
          <div className="flex flex-col gap-3">
            <Timeline buckets={buckets} hours={24} now={now} />
            <LatencyChart label={`${on ? "Internet" : "Gateway"} response time, last 24 hours`} buckets={buckets} step={bucketStep(24, every)} format={ms} height={120} />
          </div>
        );
      }}
    </Result>
  );
}

function Monitors() {
  const { monitors, go } = useApp();
  const order: Monitor["status"][] = ["down", "degraded", "pending", "up"];
  const on = [...(monitors ?? [])].filter((m) => m.enabled).sort((a, b) => order.indexOf(a.status) - order.indexOf(b.status));
  if (!on.length)
    return (
      <Empty title="Nothing is monitored yet" action={<Button onClick={() => go("monitoring")}>Open Monitoring</Button>}>
        Add devices and services to watch.
      </Empty>
    );
  return (
    <ul className="divide-y">
      {on.slice(0, 8).map((m) => (
        <li key={m.id} className="flex items-center gap-3 py-1.5">
          <Status value={m.status} iconOnly />
          <span className="min-w-0 flex-1 truncate">{m.name}</span>
          <span className="text-muted tabular-nums">{ms(m.lastMs)}</span>
          <span className="w-16 text-right text-muted tabular-nums">{percent(m.uptime24h)}</span>
        </li>
      ))}
    </ul>
  );
}

function Discoveries() {
  const openDevice = useApp((s) => s.openDevice);
  const recent = useDevices()
    .sort((a, b) => b.firstSeen - a.firstSeen)
    .slice(0, 7);
  if (!recent.length) return <Empty title="No devices yet" action={<DiscoveryButton />} />;
  return (
    <ul className="divide-y">
      {recent.map((d) => (
        <li key={d.id}>
          <button type="button" onClick={() => openDevice(d.id)} className="flex h-8 w-full items-center gap-2.5 text-left hover:bg-raised/60">
            <DeviceIcon category={d.category} icon={d.icon} className="size-4 shrink-0 text-muted" />
            <span className="min-w-0 flex-1 truncate">{deviceName(d)}</span>
            <span className="text-xs text-muted tabular-nums">{primaryIp(d)}</span>
            <span className="text-xs text-faint tabular-nums">{dateTime(d.firstSeen, false)}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function RecentEvents() {
  const q = useQuery<NetEvent[]>("events_list", { query: { limit: 8, search: "" } }, { events: ["events"] });
  return (
    <Result query={q} empty={<Empty title="No events yet">New devices, outages and changes appear here.</Empty>}>
      {(rows) => <EventList compact events={rows} />}
    </Result>
  );
}

function InterfaceWidget() {
  const { net, live, settings, info } = useApp();
  const i = net?.active;
  if (!i) return <Empty title="No active interface">Connect to a network to see its details.</Empty>;
  const l = live[i.name];
  return (
    <Facts
      rows={[
        ["Interface", ifaceLabel(i)],
        ["Link", <Status key="l" value={i.up ? "up" : "down"} label={i.up ? "Connected" : "Not connected"} />],
        ["Link speed", i.speedBps ? rate(i.speedBps, settings?.bandwidthUnit ?? "bits") : null, "The adapter does not report it"],
        ["IPv6", i.ipv6.find((a) => !a.ip.startsWith("fe80"))?.ip ?? i.ipv6[0]?.ip, "No IPv6 address"],
        ["MAC address", i.mac, i.macHidden ? (info?.macNote ?? "Hidden from apps by the system") : "Not reported"],
        ["Received, sent", l ? `${bytes(l.rxTotal)}, ${bytes(l.txTotal)}` : null, "Not measured yet"],
      ]}
    />
  );
}

const JOBS: Record<string, string> = { discovery: "Network scan" };
function Tasks() {
  const q = useQuery<{ jobs: string[]; activeChecks: number; monitorsEnabled: number; monitorsTotal: number; autoDiscovery: boolean; discoveryIntervalMins: number; internetCheck: boolean; paused: boolean }>("tasks_list", {}, { events: ["discovery", "monitors", "settings"], every: 5000 });
  const discovery = useApp((s) => s.discovery);
  return (
    <Result query={q}>
      {(t) => (
        <Facts
          rows={[
            ["Running now", t.jobs.length ? t.jobs.map((j) => JOBS[j] ?? "Diagnostic").join(", ") + (discovery.total ? ` (${discovery.done ?? 0}/${discovery.total})` : "") : "Nothing"],
            ["Automatic scan", t.autoDiscovery ? `Every ${t.discoveryIntervalMins} minutes` : "Off"],
            ["Monitors", `${t.monitorsEnabled} of ${t.monitorsTotal} on`],
            ["Checks in progress", t.activeChecks],
            ["Internet checks", t.internetCheck ? "On" : "Off"],
            t.paused && ["Paused", "Waiting for the network to settle after a change or sleep"],
          ]}
        />
      )}
    </Result>
  );
}

const WIDGETS: Record<string, { title: string; body: () => ReactNode; more?: [PageId, string]; flush?: boolean }> = {
  overview: { title: "Network overview", body: Overview, more: ["devices", "Devices"] },
  health: { title: "Connection health", body: Health, more: ["diagnostics", "Diagnostics"] },
  bandwidth: { title: "Live traffic", body: Traffic, more: ["bandwidth", "Bandwidth"] },
  availability: { title: "Availability", body: Availability },
  map: { title: "Network map", body: () => <div className="h-56"><MapCanvas preview /></div>, more: ["map", "Open map"], flush: true },
  monitors: { title: "Monitored services", body: Monitors, more: ["monitoring", "Monitoring"] },
  discoveries: { title: "Newest devices", body: Discoveries, more: ["devices", "Devices"] },
  events: { title: "Recent events", body: RecentEvents, more: ["events", "Events"] },
  interface: { title: "Network interface", body: InterfaceWidget, more: ["settings", "Settings"] },
  tasks: { title: "Active tasks", body: Tasks },
};
const SPAN = ["", "col-span-1", "col-span-1 lg:col-span-2", "col-span-1 md:col-span-2 lg:col-span-3"];

export default function Dashboard() {
  const { settings, updateSettings } = useApp();
  const [editing, setEditing] = useState(false);
  if (!settings) return <Loading />;
  const list = settings.dashboard.filter((w) => WIDGETS[w.id]);
  const change = (id: string, patch: Partial<Widget>) => void updateSettings({ dashboard: list.map((w) => (w.id === id ? { ...w, ...patch } : w)) });
  const move = (index: number, by: number) => {
    const next = [...list];
    const [w] = next.splice(index, 1);
    if (w) next.splice(index + by, 0, w);
    void updateSettings({ dashboard: next });
  };
  return (
    <Page
      title="Dashboard"
      actions={
        <>
          <Button aria-pressed={editing} className={editing ? "border-accent" : ""} onClick={() => setEditing(!editing)}>
            <LayoutGrid />
            {editing ? "Done" : "Customize"}
          </Button>
          <DiscoveryButton />
        </>
      }
    >
      <div className="grid grid-flow-row-dense grid-cols-1 gap-3 md:grid-cols-2 lg:grid-cols-3">
        {list.map((w, i) => {
          const def = WIDGETS[w.id]!;
          if (!w.visible && !editing) return null;
          const Body = def.body;
          return (
            <Panel
              key={w.id}
              title={def.title}
              className={cn(SPAN[w.span] ?? SPAN[1], !w.visible && "opacity-60")}
              bodyClass={def.flush && !editing ? "p-0" : undefined}
              actions={
                editing ? (
                  <>
                    <IconButton label="Move earlier" disabled={i === 0} onClick={() => move(i, -1)}>
                      <ArrowLeft />
                    </IconButton>
                    <IconButton label="Move later" disabled={i === list.length - 1} onClick={() => move(i, 1)}>
                      <ArrowRight />
                    </IconButton>
                    <Button size="sm" aria-label={`Width of ${def.title}`} onClick={() => change(w.id, { span: (w.span % 3) + 1 })}>
                      {w.span} wide
                    </Button>
                    <IconButton label={w.visible ? "Hide" : "Show"} onClick={() => change(w.id, { visible: !w.visible })}>
                      {w.visible ? <Eye /> : <EyeOff />}
                    </IconButton>
                  </>
                ) : (
                  def.more && <More page={def.more[0]} label={def.more[1]} />
                )
              }
            >
              {w.visible ? <Body /> : <p className="text-xs text-muted">Hidden from the dashboard</p>}
            </Panel>
          );
        })}
      </div>
    </Page>
  );
}
