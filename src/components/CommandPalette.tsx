import { Radar, Search } from "lucide-react";
import { Dialog } from "radix-ui";
import { useState, type ReactNode } from "react";
import { deviceName, primaryIp } from "@/lib/format";
import { cn } from "@/lib/utils";
import { useApp } from "@/store";
import { DeviceIcon } from "./DeviceIcon";
import { NAV } from "./nav";

interface Item {
  id: string;
  label: string;
  hint: string;
  icon: ReactNode;
  run: () => void;
}

function Body() {
  const { devices, go, openDevice, discover, openDiag, setPalette } = useApp();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const q = query.trim().toLowerCase();
  const items: Item[] = [
    ...NAV.map((n) => ({ id: n.page, label: n.label, hint: "Page", icon: <n.icon className="size-4" />, run: () => go(n.page) })),
    { id: "scan", label: "Scan network", hint: "Action", icon: <Radar className="size-4" />, run: () => void discover("full") },
    ...(q ? (devices ?? []) : []).map((d) => ({
      id: d.id,
      label: deviceName(d),
      hint: [primaryIp(d), d.vendor, d.mac].filter(Boolean).join("  "),
      icon: <DeviceIcon category={d.category} icon={d.icon} />,
      run: () => openDevice(d.id),
    })),
  ].filter((i) => `${i.label} ${i.hint}`.toLowerCase().includes(q));
  if (/^[a-z0-9.:-]+\.[a-z0-9.:-]+$/i.test(q)) items.push({ id: "ping", label: `Ping ${q}`, hint: "Diagnostics", icon: <Search className="size-4" />, run: () => openDiag("ping", q) });
  const shown = items.slice(0, 12);
  const run = (i: Item | undefined) => {
    if (!i) return;
    setPalette(false);
    i.run();
  };
  return (
    <>
      <div className="flex items-center gap-2 border-b px-3">
        <Search className="size-4 text-faint" aria-hidden />
        <input
          autoFocus
          role="combobox"
          aria-expanded
          aria-controls="palette-list"
          aria-activedescendant={shown[index] ? `palette-${shown[index].id}` : undefined}
          aria-label="Search pages and devices"
          placeholder="Search pages and devices"
          value={query}
          spellCheck={false}
          onChange={(e) => {
            setQuery(e.target.value);
            setIndex(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") setIndex((i) => Math.min(shown.length - 1, i + 1));
            else if (e.key === "ArrowUp") setIndex((i) => Math.max(0, i - 1));
            else if (e.key === "Enter") run(shown[index]);
            else return;
            e.preventDefault();
          }}
          className="h-10 flex-1 bg-transparent outline-none placeholder:text-faint"
        />
      </div>
      <ul id="palette-list" role="listbox" aria-label="Results" className="max-h-96 overflow-y-auto p-1">
        {shown.map((i, n) => (
          <li key={i.id} id={`palette-${i.id}`} role="option" aria-selected={n === index} onMouseMove={() => setIndex(n)} onClick={() => run(i)} className={cn("flex h-8 items-center gap-2.5 rounded px-2", n === index && "bg-raised")}>
            <span className="text-muted">{i.icon}</span>
            <span className="truncate">{i.label}</span>
            <span className="ml-auto truncate text-xs text-faint tabular-nums">{i.hint}</span>
          </li>
        ))}
        {shown.length === 0 && <li className="p-4 text-center text-muted">Nothing matches “{query}”</li>}
      </ul>
    </>
  );
}

export function CommandPalette() {
  const { palette, setPalette } = useApp();
  return (
    <Dialog.Root open={palette} onOpenChange={setPalette}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-black/40" />
        <Dialog.Content aria-describedby={undefined} className="fixed top-[14%] left-1/2 z-50 w-[32rem] max-w-[calc(100vw-3rem)] -translate-x-1/2 overflow-hidden rounded-md border border-border bg-surface shadow-2xl">
          <Dialog.Title className="sr-only">Search</Dialog.Title>
          <Body />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
