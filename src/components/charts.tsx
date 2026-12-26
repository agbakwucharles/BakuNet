import { Table2 } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { Area, Bar, BarChart, CartesianGrid, ComposedChart, Line, ReferenceArea, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import { clock, dateTime, NONE } from "@/lib/format";
import type { Bucket } from "@/lib/types";
import { cn } from "@/lib/utils";
import { IconButton } from "./ui";
import { Empty } from "./common";

export interface Series {
  key: string;
  label: string;
  /** Categorical slot. Fixed per meaning: 1 = download or primary, 2 = upload or secondary. */
  slot: 1 | 2 | 3;
  area?: boolean;
}
export type Row = { ts: number } & Record<string, number | null | undefined>;

/**
 * Insert an empty row wherever samples are missing, so the line breaks
 * instead of drawing a value nobody measured.
 */
export function withGaps(rows: Row[], step: number): Row[] {
  const out: Row[] = [];
  rows.forEach((r, i) => {
    const prev = rows[i - 1];
    if (prev && r.ts - prev.ts > step * 2.5) out.push({ ts: prev.ts + step });
    out.push(r);
  });
  return out;
}

/** A line needs two points. Mark a measurement that has no neighbor, or it would be invisible. */
export const isLonely = (rows: Row[], i: number, key: string) => rows[i]?.[key] != null && rows[i - 1]?.[key] == null && rows[i + 1]?.[key] == null;
const lonely = (rows: Row[], key: string, slot: number) =>
  function LonelyDot({ cx, cy, index = 0 }: { cx?: number; cy?: number; index?: number }) {
    return isLonely(rows, index, key) ? <circle key={index} cx={cx} cy={cy} r={2.5} fill={`var(--series-${slot})`} /> : <g key={index} />;
  };

function Swatch({ slot }: { slot: number }) {
  return <span className="inline-block h-0.5 w-3 shrink-0 rounded" style={{ background: `var(--series-${slot})` }} aria-hidden />;
}

function Tooltipish({ title, rows }: { title: string; rows: { label: string; value: string; slot?: number }[] }) {
  return (
    <div className="rounded border border-border bg-raised px-2 py-1.5 text-xs shadow-lg">
      <div className="mb-1 text-muted">{title}</div>
      {rows.map((r) => (
        <div key={r.label} className="flex items-center gap-2">
          {r.slot && <Swatch slot={r.slot} />}
          <span className="text-muted">{r.label}</span>
          <span className="ml-auto pl-3 font-medium tabular-nums">{r.value}</span>
        </div>
      ))}
    </div>
  );
}

/** Legend, unit label and a table alternative around any chart. */
function Frame({ label, series, height, head, rows, empty, children }: { label: string; series: Series[]; height: number; head: string[]; rows: () => ReactNode[][]; empty: boolean; children: ReactNode }) {
  const [table, setTable] = useState(false);
  return (
    <figure className="flex min-w-0 flex-col gap-1.5" aria-label={label}>
      <figcaption className="flex h-6 items-center gap-3 text-xs text-muted">
        <span className="truncate">{label}</span>
        {series.length > 1 &&
          series.map((s) => (
            <span key={s.key} className="flex items-center gap-1.5 whitespace-nowrap">
              <Swatch slot={s.slot} />
              {s.label}
            </span>
          ))}
        <IconButton label={table ? "Show chart" : "Show as table"} className="ml-auto size-6" aria-pressed={table} onClick={() => setTable(!table)}>
          <Table2 />
        </IconButton>
      </figcaption>
      <div style={{ height }} className={cn("min-w-0", table && "overflow-auto")}>
        {empty ? (
          <Empty title="No measurements in this period" />
        ) : table ? (
          <table className="w-full text-xs tabular-nums">
            <thead className="sticky top-0 bg-surface">
              <tr>
                {head.map((h) => (
                  <th key={h} scope="col" className="h-6 px-2 text-left font-medium text-muted">
                    {h}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows().map((r, i) => (
                <tr key={i} className="border-t">
                  {r.map((c, j) => (
                    <td key={j} className="h-6 px-2 whitespace-nowrap">
                      {c}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          children
        )}
      </div>
    </figure>
  );
}

const axis = { tick: { fill: "var(--faint)", fontSize: 11 }, tickLine: false, axisLine: false } as const;
const grid = <CartesianGrid vertical={false} stroke="var(--border)" />;

function spanLabel(rows: Row[], seconds: boolean) {
  const span = (rows.at(-1)?.ts ?? 0) - (rows[0]?.ts ?? 0);
  return (ts: number) => (span > 36 * 3600e3 ? new Date(ts).toLocaleDateString(undefined, { month: "short", day: "numeric" }) : clock(ts, seconds && span < 600e3));
}

export function TimeChart({ label, rows, series, format, height = 180, step, max }: { label: string; rows: Row[]; series: Series[]; format: (v: number | null | undefined) => string; height?: number; step?: number; max?: number }) {
  const data = useMemo(() => (step ? withGaps(rows, step) : rows), [rows, step]);
  const tick = spanLabel(rows, true);
  return (
    <Frame
      label={label}
      series={series}
      height={height}
      head={["Time", ...series.map((s) => s.label)]}
      rows={() => [...rows].reverse().map((r) => [dateTime(r.ts), ...series.map((s) => format(r[s.key]))])}
      empty={rows.length === 0}
    >
      <ResponsiveContainer width="100%" height="100%">
        <ComposedChart data={data} margin={{ top: 6, right: 8, bottom: 0, left: 0 }}>
          {grid}
          <XAxis dataKey="ts" type="number" scale="time" domain={["dataMin", "dataMax"]} tickFormatter={tick} minTickGap={48} {...axis} />
          <YAxis tickFormatter={(v: number) => format(v)} width={74} domain={[0, max ?? "auto"]} tickCount={4} {...axis} />
          <Tooltip
            isAnimationActive={false}
            cursor={{ stroke: "var(--strong)" }}
            content={({ active, payload }) => {
              const row = payload?.[0]?.payload as Row | undefined;
              return active && row ? <Tooltipish title={`${dateTime(row.ts, false)}, ${clock(row.ts, true)}`} rows={series.map((s) => ({ label: s.label, slot: s.slot, value: format(row[s.key]) }))} /> : null;
            }}
          />
          {series.map((s) =>
            s.area ? (
              <Area key={s.key} dataKey={s.key} stroke={`var(--series-${s.slot})`} fill={`var(--series-${s.slot})`} fillOpacity={0.12} strokeWidth={2} isAnimationActive={false} dot={lonely(data, s.key, s.slot)} activeDot={{ r: 4, stroke: "var(--surface)", strokeWidth: 2 }} />
            ) : (
              <Line key={s.key} dataKey={s.key} stroke={`var(--series-${s.slot})`} strokeWidth={2} isAnimationActive={false} dot={lonely(data, s.key, s.slot)} activeDot={{ r: 4, stroke: "var(--surface)", strokeWidth: 2 }} />
            ),
          )}
        </ComposedChart>
      </ResponsiveContainer>
    </Frame>
  );
}

export function BarsChart({ label, rows, series, format, height = 200 }: { label: string; rows: ({ name: string } & Record<string, string | number>)[]; series: Series[]; format: (v: number) => string; height?: number }) {
  return (
    <Frame label={label} series={series} height={height} head={["Period", ...series.map((s) => s.label)]} rows={() => rows.map((r) => [r.name, ...series.map((s) => format(Number(r[s.key])))])} empty={rows.length === 0}>
      <ResponsiveContainer width="100%" height="100%">
        <BarChart data={rows} margin={{ top: 6, right: 8, bottom: 0, left: 0 }} barGap={2} maxBarSize={22}>
          {grid}
          <XAxis dataKey="name" minTickGap={16} {...axis} />
          <YAxis tickFormatter={(v: number) => format(v)} width={74} tickCount={4} {...axis} />
          <Tooltip
            isAnimationActive={false}
            cursor={{ fill: "var(--raised)" }}
            content={({ active, payload }) => {
              const row = payload?.[0]?.payload as Record<string, string | number> | undefined;
              return active && row ? <Tooltipish title={String(row.name)} rows={series.map((s) => ({ label: s.label, slot: s.slot, value: format(Number(row[s.key])) }))} /> : null;
            }}
          />
          {series.map((s) => (
            <Bar key={s.key} dataKey={s.key} fill={`var(--series-${s.slot})`} radius={[4, 4, 0, 0]} isAnimationActive={false} />
          ))}
        </BarChart>
      </ResponsiveContainer>
    </Frame>
  );
}

/** Response time over time, with failed periods shaded. */
/** Expected time between buckets. History queries return at most 160 buckets, and hourly ones past two days. */
export const bucketStep = (hours: number, intervalSecs: number) => Math.max((hours * 3600e3) / 160, intervalSecs * 1000, hours > 48 ? 3600e3 : 0);

export function LatencyChart({ label, buckets, step, format, height = 170 }: { label: string; buckets: Bucket[]; step: number; format: (v: number | null | undefined) => string; height?: number }) {
  const rows = withGaps(buckets.map((b) => ({ ts: b.ts, avgMs: b.avgMs })), step);
  const failed = buckets.filter((b) => b.ok < b.total);
  return (
    <Frame
      label={label}
      series={[]}
      height={height}
      head={["Time", "Average", "Lowest", "Highest", "Checks passed"]}
      rows={() => [...buckets].reverse().map((b) => [dateTime(b.ts), format(b.avgMs), format(b.minMs), format(b.maxMs), `${b.ok} of ${b.total}`])}
      empty={buckets.length === 0}
    >
      <ResponsiveContainer width="100%" height="100%">
        <ComposedChart data={rows} margin={{ top: 6, right: 8, bottom: 0, left: 0 }}>
          {grid}
          {failed.map((b) => (
            <ReferenceArea key={b.ts} x1={b.ts - step / 2} x2={b.ts + step / 2} fill="var(--bad)" fillOpacity={0.18} ifOverflow="hidden" />
          ))}
          <XAxis dataKey="ts" type="number" scale="time" domain={["dataMin", "dataMax"]} tickFormatter={spanLabel(rows, false)} minTickGap={48} {...axis} />
          <YAxis tickFormatter={(v: number) => format(v)} width={60} domain={[0, "auto"]} tickCount={4} {...axis} />
          <Tooltip
            isAnimationActive={false}
            cursor={{ stroke: "var(--strong)" }}
            content={({ active, payload }) => {
              const ts = (payload?.[0]?.payload as Row | undefined)?.ts;
              const b = buckets.find((x) => x.ts === ts);
              return active && b ? <Tooltipish title={dateTime(b.ts)} rows={[{ label: "Average", value: format(b.avgMs) }, { label: "Range", value: b.minMs == null ? NONE : `${format(b.minMs)} to ${format(b.maxMs)}` }, { label: "Passed", value: `${b.ok} of ${b.total}` }]} /> : null;
            }}
          />
          <Line dataKey="avgMs" stroke="var(--series-1)" strokeWidth={2} dot={lonely(rows, "avgMs", 1)} isAnimationActive={false} activeDot={{ r: 4, stroke: "var(--surface)", strokeWidth: 2 }} />
        </ComposedChart>
      </ResponsiveContainer>
    </Frame>
  );
}

/** Availability strip. Periods with no checks stay visibly empty. */
export function Timeline({ buckets, hours, now, cells = 48, className }: { buckets: Bucket[]; hours: number; now: number; cells?: number; className?: string }) {
  const width = (hours * 3600e3) / cells;
  const start = now - hours * 3600e3;
  const sums = Array.from({ length: cells }, () => ({ ok: 0, total: 0 }));
  for (const b of buckets) {
    const c = sums[Math.min(cells - 1, Math.floor((b.ts - start) / width))];
    if (c) {
      c.ok += b.ok;
      c.total += b.total;
    }
  }
  const checked = sums.reduce((a, c) => a + c.total, 0);
  const passed = sums.reduce((a, c) => a + c.ok, 0);
  return (
    <div role="img" aria-label={checked ? `${passed} of ${checked} checks passed in the last ${hours} hours` : `No checks in the last ${hours} hours`} className={cn("flex h-5 gap-px", className)}>
      {sums.map((c, i) => (
        <span
          key={i}
          title={`${dateTime(start + i * width)}: ${c.total ? `${c.ok} of ${c.total} passed` : "not checked"}`}
          className={cn("flex-1 rounded-[1px]", c.total === 0 ? "border border-border" : c.ok === c.total ? "bg-ok/75" : c.ok === 0 ? "mb-0 bg-bad" : "bg-warn")}
          style={c.total && c.ok < c.total ? { marginTop: c.ok ? 5 : 0 } : c.total ? { marginTop: 9 } : { marginTop: 14 }}
        />
      ))}
    </div>
  );
}
