import { Gauge } from "lucide-react";
import { useState } from "react";
import { BarsChart, TimeChart, type Series } from "@/components/charts";
import { Empty, Loading, Note, Page, Panel, Result, Stat } from "@/components/common";
import { Button, Select, Tabs, TabsContent, TabsList } from "@/components/ui";
import { call } from "@/lib/api";
import { bytes, ifaceLabel, percent, rate } from "@/lib/format";
import type { BandwidthPoint, Integration, UsageRow } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { attempt, useApp } from "@/store";

export const TRAFFIC: Series[] = [
  { key: "rx", label: "Download", slot: 1, area: true },
  { key: "tx", label: "Upload", slot: 2 },
];
const PERIODS = [
  { value: "1", label: "Last hour" },
  { value: "24", label: "Last 24 hours" },
  { value: "168", label: "Last 7 days" },
  { value: "720", label: "Last 30 days" },
];
const INTERVALS = [1, 2, 5, 10, 30].map((s) => ({ value: String(s), label: `Every ${s} s` }));

function Usage({ iface, monthly }: { iface: string; monthly: boolean }) {
  const q = useQuery<UsageRow[]>("bandwidth_usage", { iface, monthly }, { every: 60000 });
  return (
    <Result query={q}>
      {(rows) => (
        <BarsChart
          label={monthly ? "Data per month" : "Data per day"}
          rows={[...rows].sort((a, b) => a.period.localeCompare(b.period)).slice(monthly ? -12 : -31).map((r) => ({ name: r.period, rx: r.rxBytes, tx: r.txBytes }))}
          series={TRAFFIC}
          format={bytes}
        />
      )}
    </Result>
  );
}

function RouterTraffic() {
  const unit = useApp((s) => s.settings?.bandwidthUnit ?? "bits");
  const go = useApp((s) => s.go);
  const list = useQuery<Integration[]>("integrations_list", {}, { events: ["integrations"] });
  const ports = (list.data ?? []).flatMap((i) => (i.data?.interfaces ?? []).map((p) => ({ i, p })));
  const [pick, setPick] = useState("");
  const [hours, setHours] = useState("24");
  const chosen = ports.find(({ i, p }) => `${i.id}/${p.index}` === pick) ?? ports.find(({ p }) => p.up && p.rxBps !== null) ?? ports[0];
  const q = useQuery<{ ts: number; rxBps: number; txBps: number }[]>("integration_traffic", { id: chosen?.i.id, ifIndex: chosen?.p.index, hours: Number(hours) }, { enabled: Boolean(chosen), events: ["integrations"] });
  if (!list.data) return <Loading />;
  if (!chosen)
    return (
      <Empty icon={Gauge} title="No router or switch connected" action={<Button onClick={() => go("integrations")}>Open Integrations</Button>}>
        This computer can only measure its own traffic. Connect a router or switch over SNMP or OpenWrt to see traffic for the whole network.
      </Empty>
    );
  return (
    <div className="flex flex-col gap-4">
      <div className="flex gap-2">
        <Select label="Port" value={`${chosen.i.id}/${chosen.p.index}`} onChange={setPick} options={ports.map(({ i, p }) => ({ value: `${i.id}/${p.index}`, label: `${i.name}, ${p.alias || p.name}` }))} />
        <Select label="Period" value={hours} onChange={setHours} options={PERIODS} />
      </div>
      <Panel title={`${chosen.i.name}, ${chosen.p.alias || chosen.p.name}`}>
        <Result query={q}>
          {(rows) => (
            <TimeChart
              label="Port traffic"
              rows={rows.map((r) => ({ ts: r.ts, rx: r.rxBps, tx: r.txBps }))}
              series={[
                { key: "rx", label: "Received by port", slot: 1, area: true },
                { key: "tx", label: "Sent by port", slot: 2 },
              ]}
              format={(v) => rate(v, unit)}
              step={chosen.i.intervalSecs * 1000}
              height={260}
            />
          )}
        </Result>
      </Panel>
      <Note>
        Source: port counters read from {chosen.i.name} over {chosen.i.kind === "snmp" ? "SNMP" : "OpenWrt"} every {chosen.i.intervalSecs} seconds. Directions are as seen by that port.
      </Note>
    </div>
  );
}

export default function Bandwidth() {
  const { net, live, settings, updateSettings } = useApp();
  const [pick, setPick] = useState("");
  const [hours, setHours] = useState("24");
  const names = Object.keys(live).sort();
  const name = (pick && live[pick] ? pick : net?.active?.name) ?? names[0] ?? "";
  const cur = live[name];
  const iface = net?.interfaces.find((i) => i.name === name);
  const history = useQuery<BandwidthPoint[]>("bandwidth_history", { iface: name, hours: Number(hours) }, { enabled: Boolean(name), every: 60000 });
  if (!settings || !net) return <Loading />;
  const unit = settings.bandwidthUnit;
  const fmt = (v: number | null | undefined) => rate(v, unit);
  const last = cur?.samples.at(-1);
  // Bucket width used by history::bandwidth in the backend. It tells a gap from a slow period.
  const unitMs = Number(hours) > 48 ? 3600e3 : 60e3;
  const step = Math.max(1, Math.floor((Number(hours) * 3600e3) / 160 / unitMs)) * unitMs;

  return (
    <Page
      flush
      title="Bandwidth"
      actions={
        <>
          <Select
            label="Interface"
            value={name}
            onChange={setPick}
            options={names.map((n) => {
              const i = net.interfaces.find((x) => x.name === n);
              return { value: n, label: i ? ifaceLabel(i) : n };
            })}
          />
          <Select label="Measure" value={String(settings.bandwidthIntervalSecs)} options={INTERVALS.some((i) => i.value === String(settings.bandwidthIntervalSecs)) ? INTERVALS : [...INTERVALS, { value: String(settings.bandwidthIntervalSecs), label: `Every ${settings.bandwidthIntervalSecs} s` }]} onChange={(v) => void updateSettings({ bandwidthIntervalSecs: Number(v) })} />
          <Select label="Unit" value={unit} options={[{ value: "bits", label: "Bits per second" }, { value: "bytes", label: "Bytes per second" }]} onChange={(v) => void updateSettings({ bandwidthUnit: v as "bits" | "bytes" })} />
          <Button disabled={!name} onClick={() => void attempt(() => call<string>("report_export", { sections: ["bandwidth_daily"], format: "csv", days: 365, iface: name }), (p: string) => `Saved to ${p}`)}>
            Export CSV
          </Button>
        </>
      }
    >
      <Tabs defaultValue="local" className="flex min-h-0 flex-1 flex-col">
        <TabsList items={[{ value: "local", label: "This computer" }, { value: "router", label: "Routers and switches" }]} />
        <TabsContent value="local" className="min-h-0 flex-1 overflow-y-auto p-4">
          {!cur ? (
            <Empty icon={Gauge} title="No traffic measured yet">
              The first reading appears after two measurements.
            </Empty>
          ) : (
            <div className="flex flex-col gap-4">
              <div className="grid grid-cols-3 gap-4 rounded border border-border bg-surface p-3 xl:grid-cols-6">
                <Stat label="Download" value={fmt(last?.rxBps)} sub={`Peak ${fmt(cur.peakRxBps)}`} />
                <Stat label="Upload" value={fmt(last?.txBps)} sub={`Peak ${fmt(cur.peakTxBps)}`} />
                <Stat label="Received this session" value={bytes(cur.sessionRx)} sub={`${bytes(cur.rxTotal)} since adapter start`} />
                <Stat label="Sent this session" value={bytes(cur.sessionTx)} sub={`${bytes(cur.txTotal)} since adapter start`} />
                <Stat label="Link speed" value={fmt(iface?.speedBps)} sub={iface?.speedBps ? "Reported by the adapter" : "Not reported by the adapter"} />
                <Stat label="Utilization" value={percent(cur.utilizationPct)} sub={cur.utilizationPct === null ? "Needs a known link speed" : "Of the link speed"} />
              </div>
              <Panel title="Live traffic">
                <TimeChart label="Speed now" rows={cur.samples.map((s) => ({ ts: s.ts, rx: s.rxBps, tx: s.txBps }))} series={TRAFFIC} format={fmt} step={settings.bandwidthIntervalSecs * 1000} height={220} />
              </Panel>
              <Panel title="History" actions={<Select label="Period" value={hours} onChange={setHours} options={PERIODS} className="h-6 text-xs" />}>
                <Result query={history}>
                  {(r) => (
                    <TimeChart
                      label="Highest speed in each interval"
                      rows={r.map((p) => ({ ts: p.ts, rx: p.rxPeakBps, tx: p.txPeakBps }))}
                      series={TRAFFIC}
                      format={fmt}
                      step={step}
                      height={200}
                    />
                  )}
                </Result>
              </Panel>
              <div className="grid gap-4 xl:grid-cols-2">
                <Panel>
                  <Usage iface={name} monthly={false} />
                </Panel>
                <Panel>
                  <Usage iface={name} monthly />
                </Panel>
              </div>
              <Note>Source: the operating system's counters for {iface?.label ?? name} on this computer. They include local network traffic, and only cover the time BakuNet was open. Traffic of other devices is not visible here.</Note>
            </div>
          )}
        </TabsContent>
        <TabsContent value="router" className="min-h-0 flex-1 overflow-y-auto p-4">
          <RouterTraffic />
        </TabsContent>
      </Tabs>
    </Page>
  );
}
