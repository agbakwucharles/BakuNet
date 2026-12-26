import { useState, type ReactNode } from "react";
import { call } from "@/lib/api";
import { ifaceLabel } from "@/lib/format";
import { useQuery } from "@/lib/useQuery";
import { attempt, useApp } from "@/store";
import { ErrorNote, Facts, Note } from "./common";
import { Button, Checkbox, Field, Input, Select, Switch } from "./ui";

function Toggle({ title, children, checked, onChange }: { title: string; children: ReactNode; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="flex items-start justify-between gap-4 py-2.5">
      <div>
        <div className="font-medium">{title}</div>
        <div className="text-xs text-muted">{children}</div>
      </div>
      <Switch label={title} checked={checked} onCheckedChange={onChange} />
    </div>
  );
}

/** First run. Nothing touches the network until the person confirms a range they may administer. */
export function Onboarding() {
  const { net, settings, info, updateSettings, discover } = useApp();
  const [typed, setTyped] = useState<string | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [auto, setAuto] = useState(true);
  const [internet, setInternet] = useState(false);
  const [busy, setBusy] = useState(false);
  const cidr = (typed ?? net?.suggested ?? "").trim();
  const check = useQuery<{ cidr: string; hosts: number }>("range_check", { cidr }, { enabled: cidr !== "" });
  const usable = net?.interfaces.filter((i) => i.discoverable) ?? [];
  const active = net?.active;

  const finish = async (withRange: boolean) => {
    setBusy(true);
    const ok = await attempt(() => call("onboard", { cidr: withRange ? cidr : null, confirmed: withRange && confirmed, autoDiscovery: withRange && auto, internetCheck: internet }));
    setBusy(false);
    if (ok && withRange) void discover("full");
  };

  return (
    <div className="flex h-full items-center justify-center overflow-y-auto p-6">
      <main className="w-full max-w-xl rounded-md border border-border bg-surface">
        <header className="border-b px-5 py-4">
          <h1 className="text-base font-semibold">
            Set up Baku<span className="text-accent">Net</span>
          </h1>
          <p className="mt-0.5 text-muted">Choose which network this computer may scan. All results stay on this computer.</p>
        </header>
        <div className="flex flex-col gap-4 px-5 py-4">
          {usable.length > 1 && (
            <Field label="Network interface">
              <Select
                label="Network interface"
                value={active?.name ?? ""}
                options={usable.map((i) => ({ value: i.name, label: `${ifaceLabel(i)}, ${i.ipv4[0]?.ip ?? "no IPv4 address"}` }))}
                onChange={(name) => {
                  setTyped(null);
                  setConfirmed(false);
                  void updateSettings({ preferredInterface: name });
                }}
              />
            </Field>
          )}
          {active ? (
            <Facts rows={[["Interface", ifaceLabel(active)], ["Your address", active.ipv4.map((a) => `${a.ip}/${a.prefix}`).join(", ")], ["Gateway", active.gateway]]} />
          ) : (
            <Note tone="warn">No active network connection was found. You can finish setup now and add a range later in Settings.</Note>
          )}
          <Field label="Address range to scan" hint={check.data ? `${check.data.hosts} addresses in ${check.data.cidr}` : "For example 192.168.1.0/24"} error={cidr ? check.error?.message : null}>
            <Input
              value={typed ?? net?.suggested ?? ""}
              onChange={(e) => {
                setTyped(e.target.value);
                setConfirmed(false);
              }}
              className="font-mono"
              aria-invalid={Boolean(check.error)}
            />
          </Field>
          <Checkbox checked={confirmed} disabled={!check.data} onCheckedChange={(v) => setConfirmed(v === true)}>
            I own this network or have permission to scan it.
          </Checkbox>
          <div className="divide-y border-y">
            <Toggle title="Scan automatically" checked={auto} onChange={setAuto}>
              Repeats the scan every {settings?.discoveryIntervalMins ?? 10} minutes, so you see devices come and go.
            </Toggle>
            <Toggle title="Check internet connectivity" checked={internet} onChange={setInternet}>
              Every {settings?.internetIntervalSecs} seconds, looks up {settings?.dnsCheckName} in DNS and opens a connection to {settings?.internetEndpoints.join(" or ")}. No data is sent over it. You can change the servers in Settings.
            </Toggle>
          </div>
          {info?.macHidden && <Note>{info.macNote ?? "This system hides hardware addresses from apps, so devices are identified by name and IP address."}</Note>}
          {info?.icmpError && <ErrorNote error={info.icmpError} />}
        </div>
        <footer className="flex justify-end gap-2 border-t px-5 py-3">
          <Button disabled={busy} onClick={() => void finish(false)}>
            Set up without scanning
          </Button>
          <Button variant="primary" busy={busy} disabled={!confirmed || !check.data} onClick={() => void finish(true)}>
            Start scanning
          </Button>
        </footer>
      </main>
    </div>
  );
}
