import { FileDown } from "lucide-react";
import { useState } from "react";
import { Note, Page, Panel } from "@/components/common";
import { Button, Checkbox, Field, Select } from "@/components/ui";
import { call } from "@/lib/api";
import { attempt, useApp } from "@/store";

const SECTIONS: [string, string, string][] = [
  ["inventory", "Device inventory", "Names, addresses, types, status and tags"],
  ["services", "Monitored services", "Uptime and response times"],
  ["outages", "Outages", "Start, end, length and reason"],
  ["events", "Network events", "New devices, changes and failures"],
  ["bandwidth_daily", "Bandwidth per day", "Data received and sent by this computer"],
  ["bandwidth_monthly", "Bandwidth per month", "Data received and sent by this computer"],
];

export default function Reports() {
  const { net, live } = useApp();
  const [picked, setPicked] = useState<string[]>(["inventory", "services", "outages"]);
  const [format, setFormat] = useState("html");
  const [days, setDays] = useState("30");
  const [iface, setIface] = useState("");
  const [busy, setBusy] = useState(false);
  const csvBlocked = format === "csv" && picked.length !== 1;
  const name = iface || net?.active?.name || "";
  return (
    <Page title="Reports">
      <div className="mx-auto flex max-w-2xl flex-col gap-4">
        <Panel title="Create a report">
          <div className="flex flex-col gap-4">
            <fieldset className="flex flex-col gap-2.5">
              <legend className="mb-1.5 text-xs font-medium text-muted">Contents</legend>
              {SECTIONS.map(([id, label, what]) => (
                <Checkbox key={id} checked={picked.includes(id)} onCheckedChange={(v) => setPicked((p) => (v === true ? SECTIONS.map((s) => s[0]).filter((s) => s === id || p.includes(s)) : p.filter((s) => s !== id)))}>
                  {label}
                  <span className="block text-xs text-faint">{what}</span>
                </Checkbox>
              ))}
            </fieldset>
            <div className="grid grid-cols-3 gap-3">
              <Field label="Format">
                <Select label="Format" value={format} onChange={setFormat} options={[{ value: "html", label: "HTML, to read or print" }, { value: "json", label: "JSON" }, { value: "csv", label: "CSV" }]} />
              </Field>
              <Field label="Period">
                <Select label="Period" value={days} onChange={setDays} options={["1", "7", "30", "90", "365"].map((d) => ({ value: d, label: d === "1" ? "Last day" : `Last ${d} days` }))} />
              </Field>
              {picked.some((p) => p.startsWith("bandwidth")) && (
                <Field label="Interface">
                  <Select label="Interface" value={name} onChange={setIface} options={Object.keys(live).sort().map((n) => ({ value: n, label: n }))} />
                </Field>
              )}
            </div>
            <div className="flex items-center gap-3">
              <Button
                variant="primary"
                busy={busy}
                disabled={!picked.length || csvBlocked}
                onClick={async () => {
                  setBusy(true);
                  await attempt(() => call<string>("report_export", { sections: picked, format, days: Number(days), iface: name || null }), (p: string) => `Saved to ${p}`);
                  setBusy(false);
                }}
              >
                <FileDown />
                Save report
              </Button>
              {csvBlocked && <span className="text-xs text-warn">A CSV file holds one section. Choose exactly one.</span>}
            </div>
          </div>
        </Panel>
        <Note>Reports contain device names, addresses and your notes about the network. They never contain credentials. Check a report before you share it.</Note>
      </div>
    </Page>
  );
}
