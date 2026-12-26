import { Trash2 } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Confirm, ErrorNote, Facts, Loading, Missing, Note, Page, Result, Status, Table, td } from "@/components/common";
import { isMac } from "@/components/nav";
import { Badge, Button, Checkbox, Field, IconButton, Input, NumberInput, Select, Switch } from "@/components/ui";
import { call } from "@/lib/api";
import { bytes, dateTime, EVENT_LABELS, ifaceLabel, rate } from "@/lib/format";
import type { DiscoveryRun, Iface, Settings as S } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt, useApp } from "@/store";

type KeysOf<T> = { [K in keyof S]: S[K] extends T ? K : never }[keyof S];

function Row({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 border-b py-2.5 last:border-0">
      <div className="min-w-0">
        <div>{label}</div>
        {hint && <div className="text-xs text-faint">{hint}</div>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  );
}

function useSetting() {
  const settings = useApp((s) => s.settings)!;
  const update = useApp((s) => s.updateSettings);
  return { settings, update };
}
function Num({ k, label, hint, min, max, unit }: { k: KeysOf<number>; label: string; hint?: string; min: number; max: number; unit?: string }) {
  const { settings, update } = useSetting();
  return (
    <Row label={label} hint={hint}>
      <NumberInput aria-label={label} value={settings[k]} min={min} max={max} onCommit={(v) => void update({ [k]: v })} />
      {unit && <span className="w-14 text-xs text-muted">{unit}</span>}
    </Row>
  );
}
function Bool({ k, label, hint }: { k: KeysOf<boolean>; label: string; hint?: ReactNode }) {
  const { settings, update } = useSetting();
  return (
    <Row label={label} hint={hint}>
      <Switch label={label} checked={settings[k]} onCheckedChange={(v) => void update({ [k]: v })} />
    </Row>
  );
}
function Text({ value, label, hint, onSave, mono, type }: { value: string; label: string; hint?: string; onSave: (v: string) => void; mono?: boolean; type?: string }) {
  return (
    <Row label={label} hint={hint}>
      <Input key={value} type={type} aria-label={label} defaultValue={value} className={cn(type ? "w-28" : "w-72", mono && "font-mono")} onBlur={(e) => e.target.value.trim() !== value && onSave(e.target.value.trim())} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
    </Row>
  );
}
const Heading = ({ children }: { children: ReactNode }) => <h2 className="mt-6 mb-1 text-sm font-semibold first:mt-0">{children}</h2>;

function General() {
  const { settings, update } = useSetting();
  const info = useApp((s) => s.info);
  return (
    <>
      <Heading>Appearance</Heading>
      <Row label="Theme">
        <Select label="Theme" value={settings.theme} onChange={(theme) => void update({ theme: theme as S["theme"] })} options={[{ value: "dark", label: "Dark" }, { value: "light", label: "Light" }, { value: "system", label: "Match system" }]} />
      </Row>
      <Heading>Remote access</Heading>
      <Text label="SSH user name" hint="Used when you open a device in a terminal. Leave empty for the terminal's default." value={settings.sshUsername} onSave={(sshUsername) => void update({ sshUsername })} />
      <Heading>Keyboard shortcuts</Heading>
      <Facts
        className="mt-2"
        rows={[
          ["Open a page", isMac ? "⌘1 to ⌘0" : "Ctrl+1 to Ctrl+0"],
          ["Search", isMac ? "⌘K" : "Ctrl+K"],
          ["Settings", isMac ? "⌘," : "Ctrl+,"],
          ["Collapse the sidebar", isMac ? "⌘B" : "Ctrl+B"],
          ["Scan the network", isMac ? "⇧⌘D" : "Ctrl+Shift+D"],
        ]}
      />
      <Heading>About</Heading>
      <Facts className="mt-2" rows={[["Version", info?.version], ["License", "MIT, open source"], ["Made by", "TechWithBaku"]]} />
    </>
  );
}

const KIND: Record<Iface["kind"], string> = { ethernet: "Ethernet", wifi: "Wi-Fi", vpn: "VPN", cellular: "Cellular", bridge: "Bridge", virtual: "Virtual", loopback: "Loopback", other: "Other" };

function Interfaces() {
  const { settings, update } = useSetting();
  const { net, live } = useApp();
  const [all, setAll] = useState(false);
  if (!net) return <Loading />;
  const shown = net.interfaces.filter((i) => all || i.isDefault || (i.up && (i.ipv4.length > 0 || i.ipv6.length > 0)));
  return (
    <>
      <Row label="Interface to use" hint="Discovery and the dashboard follow this interface">
        <Select label="Interface to use" value={settings.preferredInterface} onChange={(preferredInterface) => void update({ preferredInterface })} options={[{ value: "", label: "Automatic, the default route" }, ...net.interfaces.filter((i) => i.discoverable || i.name === settings.preferredInterface).map((i) => ({ value: i.name, label: ifaceLabel(i) }))]} />
      </Row>
      {net.network && <Text key={net.network.id} label="Network name" hint={`Identified by its gateway, ${net.network.gatewayIp ?? "unknown"}`} value={net.network.name} onSave={(name) => void attempt(() => call("network_rename", { id: net.network?.id, name }))} />}
      <div className="mt-4 flex items-center justify-between">
        <h2 className="font-semibold">Interfaces on this computer</h2>
        <Checkbox checked={all} onCheckedChange={(v) => setAll(v === true)}>
          Show inactive
        </Checkbox>
      </div>
      <div className="mt-2 flex flex-col gap-3">
        {shown.map((i) => (
          <div key={i.name} className="rounded border border-border p-3">
            <div className="mb-2 flex items-center gap-2">
              <Status value={i.up ? "up" : "paused"} label={i.up ? "Connected" : "Not connected"} />
              <span className="font-medium">
                {ifaceLabel(i)}
              </span>
              <Badge>{KIND[i.kind]}</Badge>
              {i.name === net.active?.name && <Badge>In use</Badge>}
            </div>
            <Facts
              rows={[
                ["IPv4", i.ipv4.map((a) => `${a.ip}, mask ${a.netmask}`).join("; ")],
                ["IPv6", i.ipv6.map((a) => `${a.ip}/${a.prefix}`).join("; ")],
                ["MAC address", i.mac ?? (i.macHidden ? <Missing why="Hidden from apps by macOS" /> : null)],
                ["Gateway", [i.gateway, i.gatewayV6].filter(Boolean).join(", ")],
                ["DNS servers", i.dns.join(", ")],
                ["Link speed", i.speedBps ? rate(i.speedBps, settings.bandwidthUnit) : null, "The adapter does not report it"],
                ["Received, sent", live[i.name] ? `${bytes(live[i.name]!.rxTotal)}, ${bytes(live[i.name]!.txTotal)}` : null],
              ]}
            />
          </div>
        ))}
      </div>
    </>
  );
}

function Ranges() {
  const { net } = useApp();
  const [cidr, setCidr] = useState("");
  const [sure, setSure] = useState(false);
  const check = useQuery<{ cidr: string; hosts: number }>("range_check", { cidr: cidr.trim() }, { enabled: cidr.trim() !== "" });
  if (!net?.network) return <Note>Connect to a network to choose which addresses may be scanned.</Note>;
  return (
    <>
      <p className="text-xs text-muted">BakuNet only scans the ranges listed here, and only while you are connected to “{net.network.name}”.</p>
      {net.ranges.length > 0 && (
        <Table head={["Range", "Authorized", "Scan", ""]} className="my-2">
          {net.ranges.map((r) => (
            <tr key={r.id}>
              <td className={cn(td, "font-mono")}>{r.cidr}</td>
              <td className={cn(td, "text-muted")}>{dateTime(r.authorizedAt)}</td>
              <td className={td}>
                <Switch label={`Scan ${r.cidr}`} checked={r.enabled} onCheckedChange={(enabled) => void attempt(() => call("range_toggle", { id: r.id, enabled }))} />
              </td>
              <td className={cn(td, "text-right")}>
                <IconButton label={`Remove ${r.cidr}`} onClick={() => void attempt(() => call("range_delete", { id: r.id }))}>
                  <Trash2 />
                </IconButton>
              </td>
            </tr>
          ))}
        </Table>
      )}
      <div className="mt-2 flex flex-col gap-2 rounded border border-border p-3">
        <Field label="Add a range" hint={check.data ? `${check.data.hosts} addresses` : net.suggested ? `Your subnet is ${net.suggested}` : undefined} error={cidr.trim() ? check.error?.message : null}>
          <Input className="max-w-64 font-mono" value={cidr} placeholder={net.suggested ?? "192.168.1.0/24"} aria-invalid={Boolean(cidr.trim() && check.error)} onChange={(e) => setCidr(e.target.value)} />
        </Field>
        <Checkbox checked={sure} onCheckedChange={(v) => setSure(v === true)}>
          I own this network or have permission to scan it.
        </Checkbox>
        <div>
          <Button
            disabled={!sure || !check.data}
            onClick={() =>
              void attempt(() => call("range_add", { cidr: cidr.trim(), confirmed: sure }), "Range added").then((ok) => {
                if (!ok) return;
                setCidr("");
                setSure(false);
              })
            }
          >
            Add range
          </Button>
        </div>
      </div>
    </>
  );
}

function Discovery() {
  const runs = useQuery<DiscoveryRun[]>("discovery_history", {}, { events: ["devices", "network"], enabled: useApp((s) => Boolean(s.net?.network)) });
  return (
    <>
      <Heading>Authorized ranges</Heading>
      <Ranges />
      <Heading>Automatic discovery</Heading>
      <Bool k="autoDiscovery" label="Scan automatically" hint="Only runs on networks with an authorized range" />
      <Num k="discoveryIntervalMins" label="Time between scans" min={1} max={1440} unit="minutes" />
      <Num k="fullSweepEvery" label="Check every address once in" hint="Scans in between only check known devices, which is lighter on the network" min={1} max={100} unit="scans" />
      <Num k="offlineAfterMisses" label="Mark a device offline after" min={2} max={20} unit="misses" />
      <Heading>Methods</Heading>
      <Bool k="useMdns" label="Bonjour and mDNS" hint="Names and services that devices announce" />
      <Bool k="useSsdp" label="SSDP and UPnP" hint="Models of TVs, media players and routers" />
      <Bool k="useTcpFallback" label="TCP fallback" hint="Tries a few common ports when a device ignores ping" />
      <Heading>Pace</Heading>
      <Num k="discoveryConcurrency" label="Addresses checked at once" min={1} max={128} />
      <Num k="discoveryTimeoutMs" label="Wait for an answer" min={200} max={5000} unit="ms" />
      <Heading>Recent scans</Heading>
      <Result query={runs} empty={<p className="text-xs text-muted">No scans on this network yet.</p>}>
        {(r) => (
          <Table head={["Time", "Kind", "Checked", "Answered", "New", "Took", "Result"]}>
            {r.slice(0, 10).map((x) => (
              <tr key={x.id}>
                <td className={td}>{dateTime(x.startedAt)}</td>
                <td className={td}>{x.mode === "full" ? "Every address" : "Known devices"}</td>
                <td className={td}>{x.scanned}</td>
                <td className={td}>{x.responded}</td>
                <td className={td}>{x.newDevices}</td>
                <td className={td}>{((x.finishedAt - x.startedAt) / 1000).toFixed(1)} s</td>
                <td className={cn(td, "text-muted")}>{x.outcome}</td>
              </tr>
            ))}
          </Table>
        )}
      </Result>
    </>
  );
}

function Monitoring() {
  const { settings, update } = useSetting();
  return (
    <>
      <Heading>Defaults for new monitors</Heading>
      <Num k="monitorIntervalSecs" label="Check every" min={10} max={86400} unit="seconds" />
      <Num k="monitorTimeoutMs" label="Time limit" min={200} max={30000} unit="ms" />
      <Num k="monitorRetries" label="Retries within a check" min={0} max={5} />
      <Num k="monitorFailThreshold" label="Failed checks before down" min={1} max={20} />
      <Num k="monitorConcurrency" label="Checks at the same time" min={1} max={64} />
      <Num k="certWarnDays" label="Warn before a certificate expires" min={1} max={90} unit="days" />
      <Heading>Internet connectivity</Heading>
      <Bool k="internetCheck" label="Check the internet automatically" hint="Looks up the name below in DNS, then opens and closes a connection to one of the servers. No data is sent." />
      <Num k="internetIntervalSecs" label="Check every" min={10} max={3600} unit="seconds" />
      <Text label="Servers" hint="Address and port, separated by commas. An outage is reported when all of them fail." mono value={settings.internetEndpoints.join(", ")} onSave={(v) => void update({ internetEndpoints: v.split(",").map((x) => x.trim()).filter(Boolean) })} />
      <Text label="Name for DNS checks" mono value={settings.dnsCheckName} onSave={(dnsCheckName) => void update({ dnsCheckName })} />
    </>
  );
}

function Bandwidth() {
  const { settings, update } = useSetting();
  return (
    <>
      <Num k="bandwidthIntervalSecs" label="Measure every" min={1} max={60} unit="seconds" />
      <Row label="Unit">
        <Select label="Unit" value={settings.bandwidthUnit} options={[{ value: "bits", label: "Bits per second" }, { value: "bytes", label: "Bytes per second" }]} onChange={(v) => void update({ bandwidthUnit: v as S["bandwidthUnit"] })} />
      </Row>
      <Num k="utilizationAlertPct" label="Report high utilization above" hint="Needs an adapter that reports its link speed" min={10} max={100} unit="%" />
    </>
  );
}

function Diagnostics() {
  return (
    <>
      <Num k="pingCount" label="Ping requests" min={1} max={1000} />
      <Num k="pingIntervalMs" label="Time between ping requests" min={200} max={10000} unit="ms" />
      <Num k="diagTimeoutMs" label="Wait for an answer" min={200} max={10000} unit="ms" />
      <Num k="traceMaxHops" label="Most hops in a traceroute" min={1} max={64} />
      <Num k="portConcurrency" label="Ports checked at once" min={1} max={32} />
      <Num k="portRate" label="Most ports per second" min={1} max={200} />
    </>
  );
}

function Notifications() {
  const { settings, update } = useSetting();
  return (
    <>
      <Bool k="notifications" label="Show notifications" hint="Applies to the whole app" />
      <Row label="Test" hint="Shows one notification now">
        <Button onClick={() => void attempt(() => call("notification_test"), "Notification sent to the system")}>Send test</Button>
      </Row>
      <Num k="notifyCooldownMins" label="Do not repeat the same notification for" min={0} max={1440} unit="minutes" />
      <Bool k="quietHours" label="Quiet hours" hint="Events are still recorded" />
      {settings.quietHours && (
        <>
          <Text type="time" label="Quiet from" value={settings.quietStart} onSave={(quietStart) => void update({ quietStart })} />
          <Text type="time" label="Quiet until" value={settings.quietEnd} onSave={(quietEnd) => void update({ quietEnd })} />
        </>
      )}
      <Heading>Notify me about</Heading>
      <div className="mt-2 grid grid-cols-2 gap-2.5">
        {Object.entries(EVENT_LABELS).map(([k, label]) => (
          <Checkbox key={k} disabled={!settings.notifications} checked={settings.notifyKinds[k] ?? false} onCheckedChange={(v) => void update({ notifyKinds: { ...settings.notifyKinds, [k]: v === true } })}>
            {label}
          </Checkbox>
        ))}
      </div>
      <p className="mt-3 text-xs text-faint">To always or never hear about one device, open the device and choose Edit.</p>
    </>
  );
}

function Privacy() {
  const { settings, update } = useSetting();
  const info = useApp((s) => s.info);
  return (
    <>
      <p className="mb-2 text-muted">BakuNet has no account, no cloud service and no telemetry. These are the only features that contact servers outside your network. Both are off until you allow them. Monitors and lookups you start contact the hosts you enter.</p>
      <Bool k="internetCheck" label="Internet connectivity checks" hint={`Contacts ${settings.internetEndpoints.join(", ")} and looks up ${settings.dnsCheckName} in DNS`} />
      <Bool k="publicIpConsent" label="Public IP address lookup" hint={`Contacts ${settings.publicIpUrl}, only when you press the button`} />
      <Text label="Public IP address service" hint="Must use https and return the address as text" mono value={settings.publicIpUrl} onSave={(publicIpUrl) => void update({ publicIpUrl })} />
      <Heading>Permissions on this system</Heading>
      <div className="mt-2 flex flex-col gap-2">
        <Facts
          rows={[
            ["Ping and traceroute", info?.icmpError ? <Status key="p" value="down" label="Not available" /> : <Status key="p" value="up" label="Available without administrator rights" />],
            ["MAC addresses of devices", info?.macHidden ? <Status key="m" value="degraded" label="Hidden by the system" /> : <Status key="m" value="up" label="Available" />],
          ]}
        />
        {info?.icmpError && <ErrorNote error={info.icmpError} />}
        {info?.macNote && <Note>{info.macNote}</Note>}
      </div>
    </>
  );
}

function Data() {
  const { settings, update } = useSetting();
  const [dialog, setDialog] = useState<"" | "restore" | "import">("");
  const [busy, setBusy] = useState(false);
  const q = useQuery<{ sizeBytes: number; devices: number; checks: number; events: number; bandwidth: number; reach: number }>("db_info");
  const saved = (p: string) => `Saved to ${p}`;
  return (
    <>
      <Heading>Keep history</Heading>
      <Num k="rawRetentionDays" label="Every single check" min={1} max={90} unit="days" />
      <Num k="historyRetentionDays" label="Hourly summaries, outages and bandwidth" min={7} max={1825} unit="days" />
      <Num k="eventRetentionDays" label="Events and notifications" min={7} max={1825} unit="days" />
      <Heading>Database</Heading>
      <Result query={q}>{(d) => <Facts className="my-2" rows={[["Size", bytes(d.sizeBytes)], ["Devices", d.devices.toLocaleString()], ["Checks", d.checks.toLocaleString()], ["Reachability records", d.reach.toLocaleString()], ["Bandwidth records", d.bandwidth.toLocaleString()], ["Events", d.events.toLocaleString()]]} />}</Result>
      <Row label="Clean up now" hint="Deletes history past the limits above and shrinks the file. This also runs daily.">
        <Button
          busy={busy}
          onClick={async () => {
            setBusy(true);
            await attempt(() => call<number>("db_cleanup"), (n: number) => `Removed ${n.toLocaleString()} old records`);
            setBusy(false);
            q.reload();
          }}
        >
          Clean up
        </Button>
      </Row>
      <Row label="Back up" hint="Saves everything except credentials to one file">
        <Button onClick={() => void attempt(() => call<string>("db_backup"), saved)}>Back up</Button>
      </Row>
      <Row label="Restore a backup" hint="Replaces all current data">
        <Button onClick={() => setDialog("restore")}>Restore</Button>
      </Row>
      <Heading>Configuration</Heading>
      <Row label="Export configuration" hint="Settings and monitors that are not tied to a device. No credentials.">
        <Button onClick={() => void attempt(() => call<string>("config_export"), saved)}>Export</Button>
      </Row>
      <Row label="Import configuration" hint="Privacy choices and authorized ranges are never imported">
        <Button onClick={() => setDialog("import")}>Import</Button>
      </Row>
      <Heading>Logs</Heading>
      <Row label="Detail" hint="Logs stay on this computer and leave out credentials">
        <Select label="Log detail" value={settings.logLevel} onChange={(v) => void update({ logLevel: v as S["logLevel"] })} options={[{ value: "error", label: "Errors only" }, { value: "warn", label: "Warnings" }, { value: "info", label: "Normal" }, { value: "debug", label: "Detailed" }]} />
      </Row>
      <Confirm open={dialog === "restore"} title="Restore a backup" action="Choose backup" body="Restoring replaces all devices, history and settings with the contents of the backup. Credentials stay as they are. Back up first if you want to keep the current data." onClose={() => setDialog("")} onConfirm={() => attempt(() => call("db_restore"), "Backup restored")} />
      <Confirm open={dialog === "import"} title="Import configuration" action="Choose file" body="Your settings are replaced by those in the file. Monitors in the file are added to the ones you have." onClose={() => setDialog("")} onConfirm={() => attempt(() => call<number>("config_import"), (n: number) => `Settings imported, ${n} monitors added`)} />
    </>
  );
}

const SECTIONS: [string, string, () => ReactNode][] = [
  ["general", "General", General],
  ["interfaces", "Network interfaces", Interfaces],
  ["discovery", "Discovery", Discovery],
  ["monitoring", "Monitoring", Monitoring],
  ["bandwidth", "Bandwidth", Bandwidth],
  ["diagnostics", "Diagnostics", Diagnostics],
  ["notifications", "Notifications", Notifications],
  ["privacy", "Privacy", Privacy],
  ["data", "Data and backup", Data],
];

export default function Settings() {
  const [section, setSection] = useState("general");
  const loaded = useApp((s) => s.settings !== null);
  if (!loaded) return <Loading />;
  const Current = SECTIONS.find((s) => s[0] === section)?.[2] ?? General;
  return (
    <Page flush title="Settings">
      <div className="flex min-h-0 flex-1">
        <nav aria-label="Settings sections" className="flex w-44 shrink-0 flex-col gap-0.5 overflow-y-auto border-r p-2">
          {SECTIONS.map(([id, label]) => (
            <button key={id} type="button" aria-current={section === id ? "true" : undefined} onClick={() => setSection(id)} className={cn("h-7 rounded px-2 text-left text-muted hover:bg-raised/60 hover:text-foreground", section === id && "bg-raised font-medium text-foreground")}>
              {label}
            </button>
          ))}
        </nav>
        <div className="min-w-0 flex-1 overflow-y-auto p-5">
          <div className="max-w-2xl">
            <Current />
          </div>
        </div>
      </div>
    </Page>
  );
}
