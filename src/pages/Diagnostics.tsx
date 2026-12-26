import { Copy, Play, Square } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { bucketStep, LatencyChart, TimeChart, type Row } from "@/components/charts";
import { Empty, ErrorNote, Facts, Loading, Note, Page, Progress, Stat, Status, Table, td, useNow } from "@/components/common";
import { Badge, Button, Checkbox, Dialog, Field, Input, NumberInput, Select, Switch, Tabs, TabsContent, TabsList } from "@/components/ui";
import { call, on, toAppError } from "@/lib/api";
import { ago, dateTime, ms, NONE, percent } from "@/lib/format";
import { DNS_TYPES } from "@/lib/monitors";
import type { AppError, ConnectResult, DnsLookup, Hop, Leg, PingOutcome, PingStats, PortResult } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt, useApp, type DiagTool } from "@/store";

type DiagEvent = { job: string } & (
  | { type: "resolved"; ip: string }
  | { type: "ping"; seq: number; ts: number; result: PingOutcome; stats: PingStats }
  | { type: "hop"; hop: Hop }
  | { type: "hopName"; ttl: number; name: string }
  | { type: "port"; result: PortResult; done: number; total: number }
);

/** Runs one cancellable backend job at a time and stops it when the page closes. */
function useJob(onEvent: (e: DiagEvent) => void) {
  // Kept after the job ends: events and the command's result travel separately, so the last events
  // may arrive after the result.
  const id = useRef("");
  const busy = useRef(false);
  const handler = useRef(onEvent);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  useEffect(() => {
    handler.current = onEvent;
  });
  const cancel = useCallback(() => {
    if (busy.current) void call("job_cancel", { id: id.current }).catch(() => undefined);
  }, []);
  useEffect(() => on<DiagEvent>("diag", (e) => e.job === id.current && handler.current(e)), []);
  useEffect(() => cancel, [cancel]);
  const run = async <T,>(cmd: string, args: Record<string, unknown>): Promise<T | null> => {
    if (busy.current) return null;
    busy.current = true;
    const job = crypto.randomUUID();
    id.current = job;
    setRunning(true);
    setError(null);
    try {
      return await call<T>(cmd, { args: { ...args, job } });
    } catch (e) {
      const err = toAppError(e);
      if (err.kind !== "cancelled") setError(err);
      return null;
    } finally {
      busy.current = false;
      setRunning(false);
    }
  };
  return { run, cancel, running, error };
}

function useHost(): [string, (h: string) => void] {
  const host = useApp((s) => s.diag.host);
  const setDiag = useApp((s) => s.setDiag);
  return [host, (h) => setDiag({ host: h })];
}

function Form({ onSubmit, running, onStop, start, disabled, children }: { onSubmit: () => void; running: boolean; onStop?: () => void; start: string; disabled?: boolean; children: ReactNode }) {
  return (
    <form
      className="flex flex-wrap items-end gap-3 border-b pb-4"
      onSubmit={(e: FormEvent) => {
        e.preventDefault();
        if (!running && !disabled) onSubmit();
      }}
    >
      {children}
      {running && onStop ? (
        <Button onClick={onStop}>
          <Square />
          Stop
        </Button>
      ) : (
        <Button type="submit" variant="primary" disabled={disabled} busy={running}>
          {!running && <Play />}
          {start}
        </Button>
      )}
    </form>
  );
}

function HostField({ label = "Host name or IP address" }: { label?: string }) {
  const [host, setHost] = useHost();
  const gateway = useApp((s) => s.net?.active?.gateway);
  return (
    <Field label={label}>
      <Input autoFocus className="w-64 font-mono" value={host} placeholder={gateway ?? "example.com"} onChange={(e) => setHost(e.target.value)} />
    </Field>
  );
}

const copyText = (text: string) => void attempt(() => navigator.clipboard.writeText(text), "Results copied");
const outcome = (r: PingOutcome) =>
  r.status === "reply" ? `Reply from ${r.from}, ${ms(r.ms)}${r.ttl === null ? "" : `, TTL ${r.ttl}`}` : r.status === "timeout" ? "No reply in time" : r.status === "ttl_expired" ? `TTL expired at ${r.from}` : `Unreachable: ${r.reason}`;

function Ping() {
  const settings = useApp((s) => s.settings)!;
  const [host] = useHost();
  const [forever, setForever] = useState(false);
  const [count, setCount] = useState(settings.pingCount);
  const [interval, setInterval] = useState(settings.pingIntervalMs);
  const [ip, setIp] = useState("");
  const [stats, setStats] = useState<PingStats | null>(null);
  const [log, setLog] = useState<{ seq: number; ts: number; result: PingOutcome }[]>([]);
  const job = useJob((e) => {
    if (e.type === "resolved") setIp(e.ip);
    if (e.type === "ping") {
      setStats(e.stats);
      setLog((l) => [...l.slice(-599), { seq: e.seq, ts: e.ts, result: e.result }]);
    }
  });
  const rows: Row[] = log.map((l) => ({ ts: l.ts, ms: l.result.status === "reply" ? l.result.ms : null }));
  return (
    <div className="flex flex-col gap-4">
      <Form
        start="Start ping"
        running={job.running}
        onStop={job.cancel}
        disabled={!host.trim()}
        onSubmit={() => {
          setLog([]);
          setStats(null);
          setIp("");
          void job.run<PingStats>("diag_ping", { host: host.trim(), count: forever ? null : count, intervalMs: interval, timeoutMs: settings.diagTimeoutMs });
        }}
      >
        <HostField />
        <Field label="Requests">
          <NumberInput value={count} min={1} max={1000} onCommit={setCount} disabled={forever} />
        </Field>
        <Field label="Interval (ms)">
          <NumberInput value={interval} min={200} max={10000} onCommit={setInterval} />
        </Field>
        <Checkbox className="pb-1.5" checked={forever} onCheckedChange={(v) => setForever(v === true)}>
          Until stopped
        </Checkbox>
      </Form>
      {job.error && <ErrorNote error={job.error} />}
      {stats ? (
        <>
          <div className="grid grid-cols-4 gap-4 xl:grid-cols-7">
            <Stat label="Sent" value={stats.sent} />
            <Stat label="Received" value={stats.received} />
            <Stat label="Packet loss" value={percent(stats.lossPct)} />
            <Stat label="Lowest" value={ms(stats.minMs)} />
            <Stat label="Average" value={ms(stats.avgMs)} />
            <Stat label="Highest" value={ms(stats.maxMs)} />
            <Stat label="Jitter" value={ms(stats.jitterMs)} />
          </div>
          <TimeChart label={`Response time of ${ip}. Gaps are lost packets.`} rows={rows} series={[{ key: "ms", label: "Response", slot: 1 }]} format={ms} height={200} />
          <div>
            <div className="mb-1 flex items-center justify-between">
              <h3 className="text-xs font-semibold">Replies</h3>
              <Button size="sm" variant="ghost" onClick={() => copyText(log.map((l) => `${l.seq}\t${new Date(l.ts).toISOString()}\t${outcome(l.result)}`).join("\n"))}>
                <Copy />
                Copy
              </Button>
            </div>
            <ol className="selectable max-h-60 overflow-y-auto rounded border border-border bg-surface p-2 font-mono text-xs">
              {[...log].reverse().map((l) => (
                <li key={l.seq} className={l.result.status === "reply" ? "" : "text-bad"}>
                  <span className="inline-block w-12 text-faint">{l.seq}</span>
                  {outcome(l.result)}
                </li>
              ))}
            </ol>
          </div>
        </>
      ) : job.running ? (
        <Loading label="Waiting for the first reply" />
      ) : (
        !job.error && <Empty title="Measure response time and packet loss">Enter a host to begin.</Empty>
      )}
    </div>
  );
}

function Trace() {
  const settings = useApp((s) => s.settings)!;
  const [host] = useHost();
  const [family, setFamily] = useState("");
  const [names, setNames] = useState(false);
  const [hops, setHops] = useState<Hop[]>([]);
  const [labels, setLabels] = useState<Record<number, string>>({});
  const [ip, setIp] = useState("");
  const [reached, setReached] = useState<boolean | null>(null);
  const job = useJob((e) => {
    if (e.type === "resolved") setIp(e.ip);
    if (e.type === "hop") setHops((h) => [...h, e.hop]);
    if (e.type === "hopName") setLabels((l) => ({ ...l, [e.ttl]: e.name }));
  });
  const best = (h: Hop) => {
    const v = h.rtts.filter((r) => r !== null);
    return v.length ? Math.min(...v) : null;
  };
  const top = Math.max(1, ...hops.map((h) => best(h) ?? 0));
  return (
    <div className="flex flex-col gap-4">
      <Form
        start="Trace route"
        running={job.running}
        onStop={job.cancel}
        disabled={!host.trim()}
        onSubmit={() => {
          setHops([]);
          setLabels({});
          setReached(null);
          setIp("");
          void job.run<{ reached: boolean }>("diag_trace", { host: host.trim(), maxHops: settings.traceMaxHops, timeoutMs: Math.min(5000, settings.diagTimeoutMs), family: family ? Number(family) : null, resolveNames: names }).then((r) => r && setReached(r.reached));
        }}
      >
        <HostField />
        <Field label="Protocol">
          <Select label="Protocol" value={family} onChange={setFamily} options={[{ value: "", label: "Automatic" }, { value: "4", label: "IPv4" }, { value: "6", label: "IPv6" }]} />
        </Field>
        <Checkbox className="pb-1.5" checked={names} onCheckedChange={(v) => setNames(v === true)}>
          Look up names of hops in DNS
        </Checkbox>
      </Form>
      {job.error && <ErrorNote error={job.error} />}
      {hops.length > 0 && (
        <>
          <Table head={["Hop", "Address", "Name", "Probes", "Best", ""]}>
            {hops.map((h) => {
              const b = best(h);
              return (
                <tr key={h.ttl}>
                  <td className={td}>{h.ttl}</td>
                  <td className={cn(td, "selectable font-mono text-xs")}>{h.addrs.join(", ") || <span className="text-faint">No answer</span>}</td>
                  <td className={cn(td, "selectable max-w-64 truncate text-muted")}>{labels[h.ttl] ?? ""}</td>
                  <td className={cn(td, "text-muted")}>{h.rtts.map((r) => (r === null ? "lost" : ms(r))).join("  ")}</td>
                  <td className={td}>{ms(b)}</td>
                  <td className={cn(td, "w-1/4 min-w-32")}>
                    {b !== null && <div className="h-2 rounded-r" style={{ width: `${Math.max(1, (b / top) * 100)}%`, background: "var(--series-1)" }} aria-hidden />}
                    {h.note && <span className="text-xs text-warn">{h.note}</span>}
                  </td>
                </tr>
              );
            })}
          </Table>
          <div className="flex items-center justify-between">
            <span role="status">
              {job.running ? `Tracing ${ip}` : reached === true ? <Status value="up" label={`Reached ${ip} in ${hops.length} hops`} /> : reached === false ? <Status value="degraded" label={`${ip} was not reached within ${hops.length} hops`} /> : "Stopped"}
            </span>
            <Button size="sm" variant="ghost" onClick={() => copyText(hops.map((h) => [h.ttl, h.addrs.join(",") || "*", labels[h.ttl] ?? "", ...h.rtts.map((r) => (r === null ? "*" : ms(r)))].join("\t")).join("\n"))}>
              <Copy />
              Copy
            </Button>
          </div>
          <Note>Routers may ignore or delay these probes. A hop without an answer is not a fault if later hops respond.</Note>
        </>
      )}
      {!hops.length && (job.running ? <Loading label="Tracing" /> : !job.error && <Empty title="See the path to a host">Each row is one router on the way.</Empty>)}
    </div>
  );
}

function Dns() {
  const [host, setHost] = useHost();
  const servers = useApp((s) => s.net?.active?.dns ?? []);
  const [kind, setKind] = useState("A");
  const [server, setServer] = useState("");
  const [state, setState] = useState<{ busy: boolean; data?: DnsLookup; error?: AppError }>({ busy: false });
  return (
    <div className="flex flex-col gap-4">
      <Form
        start="Look up"
        running={state.busy}
        disabled={!host.trim()}
        onSubmit={() => {
          setState({ busy: true });
          call<DnsLookup>("diag_dns", { name: host.trim(), kind, server: server.trim() || null }).then(
            (data) => setState({ busy: false, data }),
            (e: unknown) => setState({ busy: false, error: toAppError(e) }),
          );
        }}
      >
        <Field label={kind === "PTR" ? "IP address" : "Name"}>
          <Input autoFocus className="w-64 font-mono" value={host} placeholder={kind === "PTR" ? "192.168.1.1" : "example.com"} onChange={(e) => setHost(e.target.value)} />
        </Field>
        <Field label="Record type">
          <Select label="Record type" value={kind} onChange={setKind} options={DNS_TYPES.map((v) => ({ value: v, label: v }))} />
        </Field>
        <Field label="DNS server">
          <Input className="w-52 font-mono" value={server} placeholder={servers[0] ? `System (${servers[0]})` : "System"} onChange={(e) => setServer(e.target.value)} />
        </Field>
      </Form>
      {state.error && <ErrorNote error={state.error} />}
      {state.data ? (
        <>
          <Facts rows={[["Question", `${state.data.query} ${kind}`], ["Answered by", state.data.server], ["Time", ms(state.data.ms)]]} />
          {state.data.answers.length ? (
            <Table head={["Name", "Type", "TTL", "Value"]}>
              {state.data.answers.map((a, i) => (
                <tr key={i}>
                  <td className={cn(td, "selectable")}>{a.name}</td>
                  <td className={td}>{a.type}</td>
                  <td className={td}>{a.ttl}</td>
                  <td className="selectable px-2 py-1.5 font-mono text-xs break-all">{a.value}</td>
                </tr>
              ))}
            </Table>
          ) : (
            <Empty title="No records">{state.data.empty_reason ?? "The server answered, but it has no record of this type."}</Empty>
          )}
        </>
      ) : state.busy ? (
        <Loading label="Asking the DNS server" />
      ) : (
        !state.error && <Empty title="Query DNS records">Choose a record type and, if you like, a specific server.</Empty>
      )}
    </div>
  );
}

const RESULT = { open: ["up", "Open"], closed: ["paused", "Closed"], indeterminate: ["unknown", "No answer"] } as const;
function PortState({ result }: { result: ConnectResult }) {
  const [icon, label] = RESULT[result.state];
  return <Status value={icon} label={label} />;
}

function Tcp() {
  const settings = useApp((s) => s.settings)!;
  const [host] = useHost();
  const [port, setPort] = useState(443);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [rows, setRows] = useState<{ id: number; host: string; ip: string; port: number; service: string | null; result: ConnectResult }[]>([]);
  return (
    <div className="flex flex-col gap-4">
      <Form
        start="Test connection"
        running={busy}
        disabled={!host.trim()}
        onSubmit={() => {
          setBusy(true);
          setError(null);
          call<Omit<(typeof rows)[number], "id" | "host">>("diag_tcp", { host: host.trim(), port, timeoutMs: settings.diagTimeoutMs })
            .then(
              (r) => setRows((x) => [{ ...r, host: host.trim(), id: Date.now() }, ...x].slice(0, 50)),
              (e: unknown) => setError(toAppError(e)),
            )
            .finally(() => setBusy(false));
        }}
      >
        <HostField />
        <Field label="Port">
          <NumberInput value={port} min={1} max={65535} onCommit={setPort} />
        </Field>
      </Form>
      {error && <ErrorNote error={error} />}
      {rows.length ? (
        <Table head={["Result", "Host", "Address", "Port", "Usual service", "Time"]}>
          {rows.map((r) => (
            <tr key={r.id}>
              <td className={td}>
                <PortState result={r.result} />
              </td>
              <td className={td}>{r.host}</td>
              <td className={cn(td, "font-mono text-xs")}>{r.ip}</td>
              <td className={td}>{r.port}</td>
              <td className={cn(td, "text-muted")}>{r.service ?? NONE}</td>
              <td className={cn(td, "text-muted")}>{r.result.state === "indeterminate" ? r.result.reason : ms(r.result.ms)}</td>
            </tr>
          ))}
        </Table>
      ) : (
        !error && <Empty title="Test one TCP port">Opens a connection and closes it again without sending data.</Empty>
      )}
    </div>
  );
}

function Ports() {
  const settings = useApp((s) => s.settings)!;
  const openDevice = useApp((s) => s.openDevice);
  const [host] = useHost();
  const [ports, setPorts] = useState("22,53,80,139,443,445,3306,5432,6379,8080,8443");
  const [confirming, setConfirming] = useState(false);
  const [agreed, setAgreed] = useState(false);
  const [all, setAll] = useState(false);
  const [rows, setRows] = useState<PortResult[]>([]);
  const [progress, setProgress] = useState({ done: 0, total: 0 });
  const [end, setEnd] = useState<{ ip: string; deviceId: string | null } | null>(null);
  const job = useJob((e) => {
    if (e.type !== "port") return;
    setRows((r) => [...r, e.result]);
    setProgress({ done: e.done, total: e.total });
  });
  const start = () => {
    setConfirming(false);
    setRows([]);
    setEnd(null);
    setProgress({ done: 0, total: 0 });
    void job.run<{ ip: string; deviceId: string | null }>("diag_ports", { host: host.trim(), ports, authorizedHost: host.trim() }).then((r) => r && setEnd(r));
  };
  const count = (s: ConnectResult["state"]) => rows.filter((r) => r.state === s).length;
  const shown = rows.filter((r) => all || r.state === "open").sort((a, b) => a.port - b.port);
  return (
    <div className="flex flex-col gap-4">
      <Form
        start="Check ports"
        running={job.running}
        onStop={job.cancel}
        disabled={!host.trim() || !ports.trim()}
        onSubmit={() => {
          setAgreed(false);
          setConfirming(true);
        }}
      >
        <HostField />
        <Field label="Ports" className="min-w-72 flex-1">
          <Input className="font-mono" value={ports} placeholder="22,80,8000-8100" onChange={(e) => setPorts(e.target.value)} />
        </Field>
      </Form>
      {job.error && <ErrorNote error={job.error} />}
      {(job.running || rows.length > 0) && (
        <>
          <div className="flex items-center gap-3">
            <Progress {...progress} label="Ports checked" />
            <span className="shrink-0 text-xs text-muted tabular-nums">
              {progress.done} of {progress.total || "?"}
            </span>
          </div>
          <div className="flex items-center gap-4">
            <span>{count("open")} open</span>
            <span>{count("closed")} closed</span>
            <span>{count("indeterminate")} without an answer</span>
            <Checkbox className="ml-auto" checked={all} onCheckedChange={(v) => setAll(v === true)}>
              Show every port
            </Checkbox>
          </div>
          {shown.length > 0 ? (
            <Table head={["Port", "Result", "Usual service", "Detail"]}>
              {shown.map((r) => (
                <tr key={r.port}>
                  <td className={td}>{r.port}</td>
                  <td className={td}>
                    <PortState result={r} />
                  </td>
                  <td className={cn(td, "text-muted")}>{r.service ?? NONE}</td>
                  <td className={cn(td, "text-muted")}>{r.state === "indeterminate" ? r.reason : ms(r.ms)}</td>
                </tr>
              ))}
            </Table>
          ) : (
            !job.running && <Empty title="No open ports found" />
          )}
          {end?.deviceId && (
            <p className="text-xs text-muted">
              Open ports were saved to this device.{" "}
              <button type="button" className="underline" onClick={() => openDevice(end.deviceId!)}>
                Open device
              </button>
            </p>
          )}
          <Note>“No answer” means a firewall dropped the request or the reply was too slow. The port may be open or closed. Service names are the usual use of the port, not a test of what runs there.</Note>
        </>
      )}
      {!job.running && !rows.length && !job.error && <Empty title="Find open TCP ports on a host you administer">Checks run at up to {settings.portRate} ports per second with ordinary connections.</Empty>}
      <Dialog
        open={confirming}
        title="Confirm the port check"
        onClose={() => setConfirming(false)}
        footer={
          <>
            <Button onClick={() => setConfirming(false)}>Cancel</Button>
            <Button variant="primary" disabled={!agreed} onClick={start}>
              Check ports
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <Facts rows={[["Host", host.trim()], ["Ports", ports]]} />
          <p className="text-muted">The host may log these connections, and its security software may report them.</p>
          <Checkbox checked={agreed} onCheckedChange={(v) => setAgreed(v === true)}>
            I administer this host or have permission to check it.
          </Checkbox>
        </div>
      </Dialog>
    </div>
  );
}

function LegRow({ name, leg, what }: { name: string; leg: Leg; what: string }) {
  return (
    <div className="flex items-center gap-3 border-b py-2.5 last:border-0">
      <div className="w-40 shrink-0">
        <div className="font-medium">{name}</div>
        <div className="text-xs text-faint">{what}</div>
      </div>
      <Status value={leg.ok === null ? "unknown" : leg.ok ? "up" : "down"} label={leg.ok === null ? "Not checked" : leg.ok ? "Working" : "Not working"} />
      <span className="w-20 tabular-nums">{ms(leg.ms)}</span>
      <span className="selectable min-w-0 flex-1 text-muted">{leg.detail}</span>
    </div>
  );
}

function Internet() {
  const { connectivity: c, settings, updateSettings } = useApp();
  const [busy, setBusy] = useState(false);
  const [hours, setHours] = useState("24");
  const [pub, setPub] = useState<{ ip: string; ts: number } | null>(null);
  const now = useNow();
  const q = useQuery<{ ts: number; internetMs: number | null; internetFailed: number | null; total: number }[]>("connectivity_history", { hours: Number(hours) }, { events: ["connectivity"] });
  if (!settings) return null;
  const buckets = (q.data ?? []).filter((r) => r.internetFailed !== null).map((r) => ({ ts: r.ts, total: r.total, ok: r.total - (r.internetFailed ?? 0), avgMs: r.internetMs, minMs: null, maxMs: null }));
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-3">
        <Button
          variant="primary"
          busy={busy}
          onClick={async () => {
            setBusy(true);
            await attempt(async () => useApp.setState({ connectivity: await call("connectivity_check") }));
            setBusy(false);
          }}
        >
          Check now
        </Button>
        <span className="text-xs text-muted">{c?.ts ? `Last check ${ago(c.ts, now)}` : "Not checked yet"}</span>
        <label className="ml-auto flex items-center gap-2">
          Check internet automatically
          <Switch label="Check internet automatically" checked={settings.internetCheck} onCheckedChange={(internetCheck) => void updateSettings({ internetCheck })} />
        </label>
      </div>
      {c && (
        <div className="rounded border border-border bg-surface px-3">
          <LegRow name="Gateway" what="The router of this network" leg={c.gateway} />
          <LegRow name="DNS" what="Name lookups" leg={c.dns} />
          <LegRow name="Internet" what={settings.internetEndpoints.join(", ")} leg={c.internet} />
        </div>
      )}
      {!settings.internetCheck && <Note>Internet checks are off, so BakuNet only tests the gateway. Turning them on looks up {settings.dnsCheckName} in DNS and opens a connection to {settings.internetEndpoints.join(" or ")}.</Note>}
      <div className="flex justify-end">
        <Select label="Period" value={hours} onChange={setHours} options={[{ value: "1", label: "Last hour" }, { value: "24", label: "Last 24 hours" }, { value: "168", label: "Last 7 days" }]} />
      </div>
      <LatencyChart label="Internet response time. Shaded periods had failed checks." buckets={buckets} step={bucketStep(Number(hours), settings.internetIntervalSecs)} format={ms} />
      <div className="flex items-center gap-3 rounded border border-border bg-surface px-3 py-2">
        <div className="min-w-0 flex-1">
          <div className="font-medium">Public IP address {pub && <Badge>{dateTime(pub.ts)}</Badge>}</div>
          <div className="selectable text-xs text-muted">{pub ? pub.ip : settings.publicIpConsent ? `Asks ${settings.publicIpUrl} when you press the button` : `Off. The lookup contacts ${settings.publicIpUrl}, which then sees your address.`}</div>
        </div>
        {settings.publicIpConsent ? (
          <Button onClick={() => void attempt(async () => setPub(await call("public_ip")))}>Look up</Button>
        ) : (
          <Button onClick={() => void updateSettings({ publicIpConsent: true })}>Allow lookups</Button>
        )}
      </div>
    </div>
  );
}

const TOOLS: { value: DiagTool; label: string; el: ReactNode }[] = [
  { value: "ping", label: "Ping", el: <Ping /> },
  { value: "trace", label: "Traceroute", el: <Trace /> },
  { value: "dns", label: "DNS lookup", el: <Dns /> },
  { value: "tcp", label: "TCP connection", el: <Tcp /> },
  { value: "ports", label: "Port check", el: <Ports /> },
  { value: "internet", label: "Internet", el: <Internet /> },
];

export default function Diagnostics() {
  const { diag, setDiag, settings, info } = useApp();
  if (!settings) return <Loading />;
  return (
    <Page flush title="Diagnostics">
      <Tabs value={diag.tool} onValueChange={(v) => setDiag({ tool: v as DiagTool })} className="flex min-h-0 flex-1 flex-col">
        <TabsList items={TOOLS} />
        <div className="min-h-0 flex-1 overflow-y-auto p-4">
          <div className="mx-auto max-w-5xl">
            {info?.icmpError && ["ping", "trace"].includes(diag.tool) && (
              <div className="mb-4">
                <Note tone="warn">{info.icmpError}</Note>
              </div>
            )}
            {TOOLS.map((t) => (
              <TabsContent key={t.value} value={t.value}>
                {t.el}
              </TabsContent>
            ))}
          </div>
        </div>
      </Tabs>
    </Page>
  );
}
