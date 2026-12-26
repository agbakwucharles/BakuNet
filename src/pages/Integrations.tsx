import { Pencil, Plug, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useState } from "react";
import { Confirm, Empty, ErrorNote, Facts, Note, Page, Panel, Result, Status, Table, td, useNow } from "@/components/common";
import { Badge, Button, Checkbox, Dialog, Field, IconButton, Input, NumberInput, Select, Switch, Tabs, TabsContent, TabsList } from "@/components/ui";
import { call } from "@/lib/api";
import { ago, bytes, duration, rate } from "@/lib/format";
import type { Integration, Snapshot } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt, useApp } from "@/store";

const KINDS = { snmp: "SNMP router, switch or access point", openwrt: "OpenWrt router" };
const opts = (...v: string[]) => v.map((value) => ({ value, label: value }));

function Editor({ initial, onClose }: { initial: Integration | null; onClose: () => void }) {
  const gateway = useApp((s) => s.net?.active?.gateway ?? "");
  const [kind, setKind] = useState<Integration["kind"]>(initial?.kind ?? "snmp");
  const [f, setF] = useState({ name: initial?.name ?? "", host: initial?.host ?? gateway, port: initial?.port ?? 161, enabled: initial?.enabled ?? true, intervalSecs: initial?.intervalSecs ?? 60 });
  const [config, setConfig] = useState<Record<string, unknown>>({ version: "3", level: "authPriv", authProtocol: "SHA256", privProtocol: "AES128", username: "", tls: true, allowInvalidCert: false, ...initial?.config });
  const [secret, setSecret] = useState<Record<string, string>>({});
  const [replace, setReplace] = useState(!initial?.hasSecret);
  const [busy, setBusy] = useState(false);
  const cfg = (k: string) => (typeof config[k] === "string" ? config[k] : "");
  const setC = (patch: Record<string, unknown>) => setConfig((c) => ({ ...c, ...patch }));
  const pick = (k: Integration["kind"]) => {
    setKind(k);
    setF((x) => ({ ...x, port: k === "snmp" ? 161 : config.tls ? 443 : 80 }));
    if (k === "openwrt" && !cfg("username")) setC({ username: "root" });
  };
  const v3 = cfg("version") === "3";
  const level = cfg("level");
  const password = (key: string, label: string) => (
    <Field label={label}>
      <Input type="password" autoComplete="new-password" value={secret[key] ?? ""} onChange={(e) => setSecret((s) => ({ ...s, [key]: e.target.value }))} />
    </Field>
  );

  const save = async () => {
    setBusy(true);
    const keys = kind === "snmp" ? (v3 ? ["version", "username", "level", "authProtocol", "privProtocol"] : ["version"]) : ["username", "tls", "allowInvalidCert"];
    let id = "";
    const saved = await attempt(async () => {
      id = await call<string>("integration_save", {
        integration: { id: initial?.id ?? null, kind, ...f, name: f.name.trim() || f.host, config: Object.fromEntries(keys.map((k) => [k, config[k]])), secret: replace ? secret : null },
      });
    });
    setBusy(false);
    if (!saved) return;
    onClose();
    if (f.enabled) await attempt(() => call("integration_sync", { id }), "Connected and read");
  };

  return (
    <Dialog
      open
      wide
      onClose={onClose}
      title={initial ? "Edit integration" : "Add integration"}
      description="BakuNet only reads from the device. It never changes its configuration."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" busy={busy} disabled={!f.host.trim()} onClick={() => void save()}>
            Save and connect
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-3">
        <Field label="Type">
          <Select label="Type" disabled={initial !== null} value={kind} onChange={(k) => pick(k as Integration["kind"])} options={Object.entries(KINDS).map(([value, label]) => ({ value, label }))} />
        </Field>
        <Field label="Name">
          <Input value={f.name} placeholder={f.host} maxLength={80} onChange={(e) => setF({ ...f, name: e.target.value })} />
        </Field>
        <Field label="Address">
          <Input className="font-mono" value={f.host} onChange={(e) => setF({ ...f, host: e.target.value.trim() })} />
        </Field>
        <Field label="Port">
          <NumberInput className="w-full" value={f.port} min={1} max={65535} onCommit={(port) => setF((x) => ({ ...x, port }))} />
        </Field>
        <Field label="Read every (seconds)">
          <NumberInput className="w-full" value={f.intervalSecs} min={30} max={86400} onCommit={(intervalSecs) => setF((x) => ({ ...x, intervalSecs }))} />
        </Field>
        {kind === "snmp" ? (
          <>
            <Field label="SNMP version">
              <Select label="SNMP version" value={cfg("version")} onChange={(version) => setC({ version })} options={[{ value: "3", label: "SNMPv3" }, { value: "2c", label: "SNMPv2c, not encrypted" }]} />
            </Field>
            {v3 && (
              <>
                <Field label="User name">
                  <Input value={cfg("username")} onChange={(e) => setC({ username: e.target.value })} />
                </Field>
                <Field label="Security level">
                  <Select
                    label="Security level"
                    value={level}
                    onChange={(l) => setC({ level: l })}
                    options={[
                      { value: "authPriv", label: "Authentication and encryption" },
                      { value: "authNoPriv", label: "Authentication only" },
                      { value: "noAuthNoPriv", label: "No security" },
                    ]}
                  />
                </Field>
                {level !== "noAuthNoPriv" && (
                  <Field label="Authentication protocol">
                    <Select label="Authentication protocol" value={cfg("authProtocol")} onChange={(authProtocol) => setC({ authProtocol })} options={opts("SHA512", "SHA256", "SHA1", "MD5")} />
                  </Field>
                )}
                {level === "authPriv" && (
                  <Field label="Encryption protocol">
                    <Select label="Encryption protocol" value={cfg("privProtocol")} onChange={(privProtocol) => setC({ privProtocol })} options={opts("AES256", "AES128", "DES")} />
                  </Field>
                )}
              </>
            )}
          </>
        ) : (
          <>
            <Field label="User name">
              <Input value={cfg("username")} onChange={(e) => setC({ username: e.target.value })} />
            </Field>
            <Checkbox
              className="col-span-2"
              checked={config.tls === true}
              onCheckedChange={(v) => {
                setC({ tls: v === true });
                setF((x) => ({ ...x, port: v === true ? 443 : 80 }));
              }}
            >
              Use HTTPS. Without it, the password crosses the network unencrypted.
            </Checkbox>
            {config.tls === true && (
              <Checkbox className="col-span-2" checked={config.allowInvalidCert === true} onCheckedChange={(v) => setC({ allowInvalidCert: v === true })}>
                Accept the router's self-signed certificate
              </Checkbox>
            )}
          </>
        )}
        {replace ? (
          kind === "openwrt" ? (
            password("password", "Password")
          ) : !v3 ? (
            password("community", "Community string")
          ) : (
            <>
              {level !== "noAuthNoPriv" && password("authPassword", "Authentication password")}
              {level === "authPriv" && password("privPassword", "Encryption password")}
            </>
          )
        ) : (
          <div className="col-span-2 flex items-center gap-3">
            Credentials are stored in the system's credential manager.
            <Button size="sm" onClick={() => setReplace(true)}>
              Replace
            </Button>
          </div>
        )}
      </div>
      <p className="mt-3 text-xs text-faint">
        {kind === "snmp" ? "Use a read-only user or community. Interfaces, traffic, LLDP neighbors and learned MAC addresses are read where the device offers them." : "Needs the rpcd and uhttpd-mod-ubus packages. A user limited to read access is enough."}
      </p>
    </Dialog>
  );
}

function Details({ data }: { data: Snapshot }) {
  const unit = useApp((s) => s.settings?.bandwidthUnit ?? "bits");
  const yes = (up: boolean) => <Status value={up ? "up" : "paused"} label={up ? "Up" : "Down"} />;
  return (
    <Tabs defaultValue="ports">
      <TabsList
        items={[
          { value: "ports", label: "Interfaces", count: data.interfaces.length },
          { value: "clients", label: "Connected clients", count: data.clients.length },
          { value: "leases", label: "DHCP leases", count: data.leases.length },
          { value: "lldp", label: "LLDP neighbors", count: data.neighbors.length },
          { value: "macs", label: "Switch port table", count: data.macPorts.length },
        ]}
      />
      <TabsContent value="ports">
        <Table head={["Interface", "Link", "Speed", "Receiving", "Sending", "Received", "Sent"]}>
          {data.interfaces.map((p) => (
            <tr key={p.index}>
              <td className={td}>
                {p.name}
                {p.alias && <span className="text-faint"> {p.alias}</span>}
              </td>
              <td className={td}>{yes(p.up)}</td>
              <td className={td}>{rate(p.speedBps, unit)}</td>
              <td className={td}>{rate(p.rxBps, unit)}</td>
              <td className={td}>{rate(p.txBps, unit)}</td>
              <td className={cn(td, "text-muted")}>{bytes(p.rxBytes)}</td>
              <td className={cn(td, "text-muted")}>{bytes(p.txBytes)}</td>
            </tr>
          ))}
        </Table>
      </TabsContent>
      <TabsContent value="clients">
        <Table head={["Address", "MAC address", "Name"]}>
          {data.clients.map((c) => (
            <tr key={c.ip + c.mac}>
              <td className={cn(td, "font-mono text-xs")}>{c.ip}</td>
              <td className={cn(td, "font-mono text-xs")}>{c.mac}</td>
              <td className={td}>{c.hostname ?? "n/a"}</td>
            </tr>
          ))}
        </Table>
      </TabsContent>
      <TabsContent value="leases">
        <Table head={["Address", "MAC address", "Name", "Expires in"]}>
          {data.leases.map((l) => (
            <tr key={l.ip}>
              <td className={cn(td, "font-mono text-xs")}>{l.ip}</td>
              <td className={cn(td, "font-mono text-xs")}>{l.mac}</td>
              <td className={td}>{l.hostname ?? "n/a"}</td>
              <td className={td}>{l.expiresSecs === null ? "n/a" : l.expiresSecs < 0 ? "Never" : duration(l.expiresSecs * 1000)}</td>
            </tr>
          ))}
        </Table>
      </TabsContent>
      <TabsContent value="lldp">
        <Table head={["Local port", "Neighbor", "Neighbor port", "MAC address"]}>
          {data.neighbors.map((n, i) => (
            <tr key={i}>
              <td className={td}>{n.localPort}</td>
              <td className={td}>{n.remoteName ?? "n/a"}</td>
              <td className={td}>{n.remotePort ?? "n/a"}</td>
              <td className={cn(td, "font-mono text-xs")}>{n.remoteMac ?? "n/a"}</td>
            </tr>
          ))}
        </Table>
      </TabsContent>
      <TabsContent value="macs">
        <Table head={["MAC address", "Learned on port"]}>
          {data.macPorts.map((m) => (
            <tr key={m.mac + m.port}>
              <td className={cn(td, "font-mono text-xs")}>{m.mac}</td>
              <td className={td}>{m.port}</td>
            </tr>
          ))}
        </Table>
      </TabsContent>
      {data.unavailable.length > 0 && (
        <div className="p-3">
          <Note>Not available from this device: {data.unavailable.join(". ")}</Note>
        </div>
      )}
    </Tabs>
  );
}

function Card({ item: i, onEdit, onDelete }: { item: Integration; onEdit: () => void; onDelete: () => void }) {
  const now = useNow();
  const [busy, setBusy] = useState(false);
  return (
    <Panel
      title={
        <span className="flex items-center gap-2">
          {i.name}
          <Badge>{i.kind === "snmp" ? (i.config.version === "2c" ? "SNMPv2c" : "SNMPv3") : "OpenWrt"}</Badge>
        </span>
      }
      bodyClass="p-0"
      actions={
        <>
          <span className="mr-2 text-xs text-muted">{i.lastSync ? `Read ${ago(i.lastSync, now)}` : "Not read yet"}</span>
          <Switch
            label={`Enable ${i.name}`}
            checked={i.enabled}
            onCheckedChange={(enabled) => void attempt(() => call("integration_save", { integration: { id: i.id, name: i.name, kind: i.kind, host: i.host, port: i.port, config: i.config, intervalSecs: i.intervalSecs, enabled, secret: null } }))}
          />
          <IconButton
            label="Read now"
            disabled={busy || !i.enabled}
            onClick={async () => {
              setBusy(true);
              await attempt(() => call("integration_sync", { id: i.id }), "Read complete");
              setBusy(false);
            }}
          >
            <RefreshCw className={busy ? "animate-spin" : ""} />
          </IconButton>
          <IconButton label="Edit" onClick={onEdit}>
            <Pencil />
          </IconButton>
          <IconButton label="Delete" onClick={onDelete}>
            <Trash2 />
          </IconButton>
        </>
      }
    >
      <div className="flex flex-col gap-3 p-3">
        {i.lastError && <ErrorNote error={i.lastError} />}
        <Facts rows={[["Address", `${i.host}:${i.port}`], ["Device name", i.data?.name], ["Description", i.data?.description], ["Running for", i.data?.uptimeSecs == null ? null : duration(i.data.uptimeSecs * 1000)]]} />
      </div>
      {i.data && <Details data={i.data} />}
    </Panel>
  );
}

export default function Integrations() {
  const q = useQuery<Integration[]>("integrations_list", {}, { events: ["integrations"] });
  const [editing, setEditing] = useState<Integration | null | "new">(null);
  const [removing, setRemoving] = useState<Integration | null>(null);
  const add = (
    <Button variant="primary" onClick={() => setEditing("new")}>
      <Plus />
      Add integration
    </Button>
  );
  return (
    <Page title="Integrations" actions={add}>
      <Result
        query={q}
        empty={
          <Empty icon={Plug} title="No integrations yet" action={add}>
            Connect a router or switch you administer to see its traffic, its connected clients and verified links. BakuNet works without one.
          </Empty>
        }
      >
        {(list) => (
          <div className="flex flex-col gap-4">
            {list.map((i) => (
              <Card key={i.id} item={i} onEdit={() => setEditing(i)} onDelete={() => setRemoving(i)} />
            ))}
          </div>
        )}
      </Result>
      {editing && <Editor initial={editing === "new" ? null : editing} onClose={() => setEditing(null)} />}
      <Confirm open={removing !== null} title="Delete integration" action="Delete integration" body={`This deletes “${removing?.name}”, its traffic history and its stored credentials. Devices it found stay.`} onClose={() => setRemoving(null)} onConfirm={() => attempt(() => call("integration_delete", { id: removing?.id }), "Integration deleted")} />
    </Page>
  );
}
