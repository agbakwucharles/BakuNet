import { useState } from "react";
import { dateTime, duration, ms, monitorTarget, percent } from "@/lib/format";
import type { Bucket, Monitor, Outage } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { bucketStep, LatencyChart, Timeline } from "./charts";
import { Empty, Facts, Result, Table, td, useNow } from "./common";
import { Select } from "./ui";
import { CircleCheck } from "lucide-react";

export const RANGES = [
  { value: "1", label: "Last hour" },
  { value: "24", label: "Last 24 hours" },
  { value: "168", label: "Last 7 days" },
  { value: "720", label: "Last 30 days" },
];

export function Outages({ rows, now, showLabel }: { rows: Outage[]; now: number; showLabel?: boolean }) {
  if (!rows.length) return <Empty icon={CircleCheck} title="No outages in this period" />;
  return (
    <Table head={[...(showLabel ? ["Affected"] : []), "Started", ...(showLabel ? ["Ended"] : []), "Lasted", "Reason"]}>
      {rows.map((o) => (
        <tr key={o.id}>
          {showLabel && <td className={td}>{o.label}</td>}
          <td className={td}>{dateTime(o.startedAt)}</td>
          {showLabel && <td className={td}>{o.endedAt ? dateTime(o.endedAt) : <span className="font-medium text-bad">Ongoing</span>}</td>}
          <td className={td}>
            {duration((o.endedAt ?? now) - o.startedAt)}
            {!showLabel && !o.endedAt && <span className="font-medium text-bad"> so far</span>}
          </td>
          <td className="selectable px-2 py-1 text-muted">{o.reason}</td>
        </tr>
      ))}
    </Table>
  );
}

export function CertExpiry({ at, now, warnDays }: { at: number; now: number; warnDays: number }) {
  const days = Math.floor((at - now) / 86400e3);
  return <span className={days < 0 ? "text-bad" : days <= warnDays ? "text-warn" : ""}>{days < 0 ? `Expired ${dateTime(at, false)}` : `${dateTime(at, false)} (${days} days)`}</span>;
}

export function MonitorDetail({ monitor: m, warnDays }: { monitor: Monitor; warnDays: number }) {
  const [hours, setHours] = useState("24");
  const now = useNow();
  const series = useQuery<Bucket[]>("monitor_series", { id: m.id, hours: Number(hours) }, { events: ["monitors"] });
  const outages = useQuery<Outage[]>("outages_list", { monitorId: m.id, hours: Number(hours) }, { events: ["monitors"] });
  return (
    <div className="flex flex-col gap-4">
      <div className="flex justify-end">
        <Select label="Period" value={hours} options={RANGES} onChange={setHours} />
      </div>
      <Result query={series}>
        {(b) => (
          <>
            <div>
              <div className="mb-1 text-xs text-muted">Availability</div>
              <Timeline buckets={b} hours={Number(hours)} now={now} />
            </div>
            <LatencyChart label="Response time" buckets={b} step={bucketStep(Number(hours), m.intervalSecs)} format={ms} />
          </>
        )}
      </Result>
      <Facts
        rows={[
          ["Target", monitorTarget(m)],
          ["Last check", m.lastCheck ? dateTime(m.lastCheck) : null, "No check has run yet"],
          ["Last result", m.lastDetail || null],
          ["Uptime, 24 hours", m.uptime24h === null ? null : percent(m.uptime24h), "No checks in this period"],
          ["Uptime, 30 days", m.uptime30d === null ? null : percent(m.uptime30d), "No checks in this period"],
          ["Schedule", `Every ${m.intervalSecs}s, ${m.timeoutMs} ms limit, down after ${m.failThreshold} failed`],
          m.certExpires !== null && ["Certificate expires", <CertExpiry key="c" at={m.certExpires} now={now} warnDays={warnDays} />],
        ]}
      />
      <div>
        <h3 className="mb-1 text-xs font-semibold">Outages</h3>
        <Result query={outages}>{(o) => <Outages rows={o} now={now} />}</Result>
      </div>
    </div>
  );
}
