import { CircleAlert, CircleCheck, Info, LoaderCircle, PanelLeft, Radar, Search, X } from "lucide-react";
import { useEffect, type ReactNode } from "react";
import { rate } from "@/lib/format";
import { call } from "@/lib/api";
import { cn } from "@/lib/utils";
import { attempt, PAGES, useApp } from "@/store";
import { CommandPalette } from "./CommandPalette";
import { NAV, isMac, mod } from "./nav";
import { Button, IconButton, Tip } from "./ui";
import { Status } from "./common";

const PHASES = { idle: "", sweep: "Checking addresses", reachability: "Checking known devices", names: "Looking up names" };

export function DiscoveryButton() {
  const discovery = useApp((s) => s.discovery);
  const discover = useApp((s) => s.discover);
  const ranges = useApp((s) => s.net?.ranges);
  if (discovery.phase !== "idle")
    return (
      <span className="flex items-center gap-2 text-muted" role="status">
        <LoaderCircle className="size-3.5 animate-spin" aria-hidden />
        <span className="tabular-nums">
          {PHASES[discovery.phase]}
          {discovery.total ? ` ${discovery.done ?? 0}/${discovery.total}` : ""}
        </span>
        <Button size="sm" onClick={() => void attempt(() => call("job_cancel", { id: "discovery" }))}>
          Stop
        </Button>
      </span>
    );
  const ready = ranges?.some((r) => r.enabled);
  return (
    <Tip text={ready ? `Check every address in the authorized ranges (${isMac ? "⇧⌘D" : "Ctrl+Shift+D"})` : "No address range is authorized on this network yet. Add one in Settings, Discovery."}>
      <span tabIndex={ready ? undefined : 0}>
        <Button variant="primary" disabled={!ready} onClick={() => void discover("full")}>
          <Radar />
          Scan network
        </Button>
      </span>
    </Tip>
  );
}

function Sidebar() {
  const { page, go, sidebar, toggleSidebar, setPalette } = useApp();
  const unfamiliar = useApp((s) => s.devices?.filter((d) => !d.recognized && !d.archived).length ?? 0);
  const down = useApp((s) => s.monitors?.filter((m) => m.enabled && m.status === "down").length ?? 0);
  const counts: Partial<Record<string, [number, string]>> = { devices: [unfamiliar, "unrecognized devices"], monitoring: [down, "monitors down"] };
  return (
    <nav aria-label="Main" className={cn("flex shrink-0 flex-col border-r bg-surface transition-[width]", sidebar ? "w-48" : "w-12")}>
      <div className={cn("flex h-11 items-center border-b", sidebar ? "justify-between pr-1.5 pl-3.5" : "justify-center")}>
        {sidebar && (
          <span className="font-semibold tracking-tight">
            Baku<span className="text-accent">Net</span>
          </span>
        )}
        <IconButton label={`${sidebar ? "Collapse" : "Expand"} sidebar (${mod}B)`} side="right" onClick={toggleSidebar}>
          <PanelLeft />
        </IconButton>
      </div>
      <div className="flex flex-1 flex-col gap-0.5 overflow-y-auto p-1.5">
        <button type="button" onClick={() => setPalette(true)} aria-label="Search" className={cn("mb-1 flex h-7 items-center gap-2 rounded border border-border bg-background px-2 text-faint hover:text-foreground", !sidebar && "justify-center px-0")}>
          <Search className="size-3.5 shrink-0" aria-hidden />
          {sidebar && (
            <>
              Search <kbd className="ml-auto font-sans text-xs">{mod}K</kbd>
            </>
          )}
        </button>
        {NAV.map((n) => {
          const [count, what] = counts[n.page] ?? [0, ""];
          const active = page === n.page;
          const item = (
            <button
              key={n.page}
              type="button"
              aria-current={active ? "page" : undefined}
              aria-label={count ? `${n.label}, ${count} ${what}` : n.label}
              onClick={() => go(n.page)}
              className={cn("relative flex h-7.5 items-center gap-2.5 rounded px-2 text-left transition-colors", active ? "bg-raised font-medium text-foreground" : "text-muted hover:bg-raised/60 hover:text-foreground", !sidebar && "justify-center px-0")}
            >
              {active && <span className="absolute top-1.5 bottom-1.5 left-0 w-0.5 rounded bg-accent" aria-hidden />}
              <n.icon className="size-4 shrink-0" aria-hidden />
              {sidebar && <span className="truncate">{n.label}</span>}
              {count > 0 && sidebar && <span title={`${count} ${what}`} className="ml-auto rounded-[3px] bg-background px-1.5 text-[11px] tabular-nums">{count}</span>}
              {count > 0 && !sidebar && <span className="absolute top-1 right-1 size-1.5 rounded-full bg-accent" aria-hidden />}
            </button>
          );
          return sidebar ? (
            item
          ) : (
            <Tip key={n.page} text={n.label} side="right">
              {item}
            </Tip>
          );
        })}
      </div>
    </nav>
  );
}

function StatusBar() {
  const { net, live, settings, connectivity, info } = useApp();
  const devices = useApp((s) => s.devices);
  const iface = net?.active;
  const sample = iface ? live[iface.name]?.samples.at(-1) : undefined;
  const unit = settings?.bandwidthUnit ?? "bits";
  const shown = devices?.filter((d) => !d.archived && d.networkId === net?.network?.id) ?? [];
  const internet = connectivity?.internet;
  return (
    <footer className="flex h-6.5 shrink-0 items-center gap-4 overflow-hidden border-t bg-surface px-3 text-xs whitespace-nowrap text-muted tabular-nums">
      <span>{iface ? `${iface.label || iface.name}, ${iface.ipv4[0]?.ip ?? iface.ipv6[0]?.ip ?? "no address"}` : "No network connection"}</span>
      {net?.network && <span className="truncate">{net.network.name}</span>}
      <span>
        {shown.filter((d) => d.status === "online").length} of {shown.length} devices online
      </span>
      {sample && (
        <span>
          Down {rate(sample.rxBps, unit)}, up {rate(sample.txBps, unit)}
        </span>
      )}
      <span className="ml-auto">
        {!settings?.internetCheck ? "Internet checks off" : internet?.ok == null ? "Internet not checked yet" : <Status value={internet.ok ? "up" : "down"} label={internet.ok ? "Internet reachable" : internet.down ? "Internet outage" : "Internet check failed"} />}
      </span>
      {info?.icmpError && (
        <Tip text={info.icmpError}>
          <span tabIndex={0}>
            <Status value="degraded" label="Ping unavailable" />
          </span>
        </Tip>
      )}
    </footer>
  );
}

function Toasts() {
  const { toasts, dismiss } = useApp();
  const icon = { ok: <CircleCheck className="text-ok" />, error: <CircleAlert className="text-bad" />, info: <Info className="text-muted" /> };
  return (
    <div className="fixed right-4 bottom-10 z-80 flex w-80 flex-col gap-2" aria-live="polite">
      {toasts.map((t) => (
        <div key={t.id} role={t.tone === "error" ? "alert" : "status"} className="flex items-start gap-2 rounded border border-border bg-raised px-3 py-2 shadow-lg [&_svg]:mt-0.5 [&_svg]:size-3.5 [&_svg]:shrink-0">
          {icon[t.tone]}
          <span className="selectable min-w-0 flex-1 break-words">{t.text}</span>
          <button type="button" aria-label="Dismiss" onClick={() => dismiss(t.id)} className="text-faint hover:text-foreground">
            <X />
          </button>
        </div>
      ))}
    </div>
  );
}

function useShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(isMac ? e.metaKey : e.ctrlKey) || e.altKey) return;
      const s = useApp.getState();
      const key = e.key.toLowerCase();
      const page = !e.shiftKey && /^[0-9]$/.test(key) ? PAGES[(Number(key) + 9) % 10] : undefined;
      if (page) s.go(page);
      else if (key === "k" && !e.shiftKey) s.setPalette(!s.palette);
      else if (key === "b" && !e.shiftKey) s.toggleSidebar();
      else if (key === "," && !e.shiftKey) s.go("settings");
      else if (key === "d" && e.shiftKey) {
        if (s.discovery.phase === "idle") void s.discover("full");
      } else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

export function Shell({ children }: { children: ReactNode }) {
  useShortcuts();
  return (
    <div className="flex h-full flex-col">
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <main className="min-w-0 flex-1">{children}</main>
      </div>
      <StatusBar />
      <Toasts />
      <CommandPalette />
    </div>
  );
}
