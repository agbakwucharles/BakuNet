import { useState } from "react";
import { call } from "@/lib/api";
import { deviceName, ms, primaryIp } from "@/lib/format";
import { DNS_TYPES, newMonitor, PRESETS } from "@/lib/monitors";
import type { MonitorInput } from "@/lib/types";
import { attempt, useApp } from "@/store";
import { Status } from "./common";
import { Button, Checkbox, Dialog, Field, Input, NumberInput, Select } from "./ui";

interface TestResult {
  ok: boolean;
  ms: number | null;
  detail: string;
}

export function MonitorDialog({ initial, onClose }: { initial: MonitorInput; onClose: () => void }) {
  const { devices, settings } = useApp();
  const [m, setM] = useState(initial);
  const [test, setTest] = useState<TestResult | null>(null);
  const [busy, setBusy] = useState<"" | "test" | "save">("");
  const set = (patch: Partial<MonitorInput>) => {
    setM((x) => ({ ...x, ...patch }));
    setTest(null);
  };
  const opt = (patch: Partial<MonitorInput["options"]>) => set({ options: { ...m.options, ...patch } });
  const device = devices?.find((d) => d.id === m.deviceId);

  const preset = (id: string) => {
    if (!settings) return;
    const host = (device && primaryIp(device)) ?? (m.kind === "http" ? "" : m.target);
    const next = newMonitor(settings, id, host, m.deviceId, device ? deviceName(device) : "");
    const auto = !m.name || PRESETS.some((p) => m.name === `${device ? deviceName(device) : ""} ${p.label}`);
    set({ kind: next.kind, port: next.port, target: next.target, name: auto ? next.name : m.name, options: { ...m.options, preset: id } });
  };

  return (
    <Dialog
      open
      wide
      onClose={onClose}
      title={m.id ? "Edit monitor" : "Add monitor"}
      footer={
        <>
          {test && (
            <span className="mr-auto flex min-w-0 items-center gap-2 truncate" role="status">
              <Status value={test.ok ? "up" : "down"} label={test.ok ? "Passed" : "Failed"} />
              <span className="truncate text-muted">
                {test.detail}
                {test.ms !== null && `, ${ms(test.ms)}`}
              </span>
            </span>
          )}
          <Button
            busy={busy === "test"}
            onClick={async () => {
              setBusy("test");
              await attempt(async () => setTest(await call<TestResult>("monitor_test", { monitor: { ...m, name: m.name || "Test" } })));
              setBusy("");
            }}
          >
            Test now
          </Button>
          <Button
            variant="primary"
            busy={busy === "save"}
            onClick={async () => {
              setBusy("save");
              const ok = await attempt(() => call("monitor_save", { monitor: m }), m.id ? "Monitor saved" : "Monitor added");
              setBusy("");
              if (ok) onClose();
            }}
          >
            Save monitor
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-3">
        <Field label="Type">
          <Select label="Type" value={m.options.preset || (m.kind === "icmp" ? "ping" : m.kind === "http" ? "https" : m.kind)} options={PRESETS.map((p) => ({ value: p.id, label: p.label }))} onChange={preset} />
        </Field>
        <Field label="Name">
          <Input value={m.name} maxLength={120} onChange={(e) => set({ name: e.target.value })} />
        </Field>
        <Field label="Device" hint={m.deviceId && m.kind !== "http" ? "Follows the device if its address changes" : undefined}>
          <Select
            label="Device"
            value={m.deviceId ?? ""}
            options={[{ value: "", label: "None" }, ...(devices ?? []).filter((d) => !d.archived || d.id === m.deviceId).map((d) => ({ value: d.id, label: `${deviceName(d)}${primaryIp(d) ? ` (${primaryIp(d)})` : ""}` }))]}
            onChange={(id) => set({ deviceId: id || null, ...(id && m.kind !== "http" && { target: "" }) })}
          />
        </Field>
        <Field label={m.kind === "http" ? "Address (URL)" : m.kind === "dns" ? "DNS server address" : "Host name or IP address"}>
          <Input value={m.target} className="font-mono" placeholder={m.kind === "http" ? "https://" : (device && primaryIp(device)) ?? ""} onChange={(e) => set({ target: e.target.value })} />
        </Field>
        {(m.kind === "tcp" || m.kind === "dns") && (
          <Field label="Port">
            <Input
              inputMode="numeric"
              value={m.port ?? ""}
              onChange={(e) => {
                const v = e.target.value.replace(/\D/g, "").slice(0, 5);
                set({ port: v ? Math.min(65535, Number(v)) : null });
              }}
            />
          </Field>
        )}
        {m.kind === "http" && (
          <>
            <Field label="Expected status codes" hint="Codes and ranges, such as 200-299,401">
              <Input value={m.options.expectedStatus} onChange={(e) => opt({ expectedStatus: e.target.value })} />
            </Field>
            <Field label="Method">
              <Select label="Method" value={m.options.method} options={["GET", "HEAD"].map((v) => ({ value: v, label: v }))} onChange={(method) => opt({ method })} />
            </Field>
            {m.options.method === "GET" && (
              <Field label="Page must contain" hint="Optional">
                <Input value={m.options.bodyContains} onChange={(e) => opt({ bodyContains: e.target.value })} />
              </Field>
            )}
          </>
        )}
        {m.kind === "dns" && (
          <>
            <Field label="Name to look up">
              <Input value={m.options.dnsName} onChange={(e) => opt({ dnsName: e.target.value })} />
            </Field>
            <Field label="Record type">
              <Select label="Record type" value={m.options.dnsType} options={DNS_TYPES.map((v) => ({ value: v, label: v }))} onChange={(dnsType) => opt({ dnsType })} />
            </Field>
          </>
        )}
        <Field label="Check every (seconds)">
          <NumberInput className="w-full" value={m.intervalSecs} min={10} max={86400} onCommit={(intervalSecs) => set({ intervalSecs })} />
        </Field>
        <Field label="Time limit (ms)">
          <NumberInput className="w-full" value={m.timeoutMs} min={200} max={30000} onCommit={(timeoutMs) => set({ timeoutMs })} />
        </Field>
        <Field label="Retries within a check">
          <NumberInput className="w-full" value={m.retries} min={0} max={5} onCommit={(retries) => set({ retries })} />
        </Field>
        <Field label="Failed checks before down">
          <NumberInput className="w-full" value={m.failThreshold} min={1} max={20} onCommit={(failThreshold) => set({ failThreshold })} />
        </Field>
        {m.kind === "tcp" && (
          <Checkbox className="col-span-2" checked={m.options.expectClosed} onCheckedChange={(v) => opt({ expectClosed: v === true })}>
            Alert when this port opens, instead of when it stops answering
          </Checkbox>
        )}
        {m.kind === "http" && (
          <Checkbox className="col-span-2" checked={m.options.allowInvalidCert} onCheckedChange={(v) => opt({ allowInvalidCert: v === true })}>
            Accept a self-signed or invalid certificate. Use this only for your own devices.
          </Checkbox>
        )}
      </div>
    </Dialog>
  );
}
