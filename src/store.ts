import { create } from "zustand";
import { call, on, toAppError } from "./lib/api";
import type { AppInfo, BandwidthUpdate, Connectivity, Device, DiscoveryProgress, DiscoverySummary, Group, IfaceLive, Monitor, NetworkState, Settings } from "./lib/types";

export const PAGES = ["dashboard", "map", "devices", "bandwidth", "monitoring", "diagnostics", "events", "integrations", "reports", "settings"] as const;
export type Page = (typeof PAGES)[number];
export type DiagTool = "ping" | "trace" | "dns" | "tcp" | "ports" | "internet";

export interface Toast {
  id: number;
  tone: "ok" | "error" | "info";
  text: string;
}

interface State {
  ready: boolean;
  fatal: string | null;
  page: Page;
  sidebar: boolean;
  palette: boolean;
  settings: Settings | null;
  info: AppInfo | null;
  net: NetworkState | null;
  devices: Device[] | null;
  groups: Group[];
  monitors: Monitor[] | null;
  live: Record<string, IfaceLive>;
  connectivity: Connectivity | null;
  discovery: DiscoveryProgress;
  lastDiscovery: DiscoverySummary | null;
  selected: string | null;
  diag: { tool: DiagTool; host: string };
  toasts: Toast[];
  go: (page: Page) => void;
  openDevice: (id: string) => void;
  select: (id: string | null) => void;
  openDiag: (tool: DiagTool, host: string) => void;
  setDiag: (diag: Partial<State["diag"]>) => void;
  toggleSidebar: () => void;
  setPalette: (open: boolean) => void;
  toast: (tone: Toast["tone"], text: string) => void;
  dismiss: (id: number) => void;
  updateSettings: (patch: Partial<Settings>) => Promise<void>;
  discover: (mode: "full" | "quick") => Promise<void>;
}

const LIVE_POINTS = 300;
let toastId = 0;
const stored = (key: string) => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};
const store = (key: string, value: string) => {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Layout preferences are a convenience, and may be unavailable.
  }
};

export const useApp = create<State>((set, get) => ({
  ready: false,
  fatal: null,
  page: PAGES.find((p) => p === stored("page")) ?? "dashboard",
  sidebar: stored("sidebar") !== "0",
  palette: false,
  settings: null,
  info: null,
  net: null,
  devices: null,
  groups: [],
  monitors: null,
  live: {},
  connectivity: null,
  discovery: { phase: "idle" },
  lastDiscovery: null,
  selected: null,
  diag: { tool: "ping", host: "" },
  toasts: [],
  go: (page) => {
    store("page", page);
    set({ page, palette: false });
  },
  openDevice: (id) => {
    get().go("devices");
    set({ selected: id });
  },
  select: (selected) => set({ selected }),
  openDiag: (tool, host) => {
    get().go("diagnostics");
    set({ diag: { tool, host } });
  },
  setDiag: (diag) => set((s) => ({ diag: { ...s.diag, ...diag } })),
  toggleSidebar: () =>
    set((s) => {
      store("sidebar", s.sidebar ? "0" : "1");
      return { sidebar: !s.sidebar };
    }),
  setPalette: (palette) => set({ palette }),
  toast: (tone, text) => {
    const id = ++toastId;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { id, tone, text }] }));
    window.setTimeout(() => get().dismiss(id), tone === "error" ? 9000 : 4500);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
  updateSettings: async (patch) => {
    const settings = get().settings;
    if (!settings) return;
    await attempt(() => call("settings_set", { settings: { ...settings, ...patch } }));
  },
  discover: async (mode) => {
    try {
      const r = await call<DiscoverySummary>("discovery_start", { mode });
      set({ lastDiscovery: r });
      get().toast("ok", `${r.responded} devices answered${r.newDevices ? `, ${r.newDevices} new` : ""}`);
      // Hidden MAC addresses are explained in place, not after every scan.
      for (const w of r.warnings) if (w !== get().info?.macNote) get().toast("info", w);
    } catch (e) {
      const err = toAppError(e);
      if (err.kind !== "cancelled") get().toast("error", err.message);
    }
  },
}));

/** Run an action and report failure. Closing a file dialog is not a failure. Returns whether it worked. */
export async function attempt(action: () => Promise<unknown>, success?: string | ((r: never) => string)): Promise<boolean> {
  try {
    const r = await action();
    if (success) useApp.getState().toast("ok", typeof success === "string" ? success : success(r as never));
    return true;
  } catch (e) {
    const err = toAppError(e);
    if (err.kind !== "cancelled") useApp.getState().toast("error", err.message);
    return false;
  }
}

export function applyBandwidth(live: Record<string, IfaceLive>, updates: BandwidthUpdate[]): Record<string, IfaceLive> {
  const out = { ...live };
  for (const { ts, rxBps, txBps, ...rest } of updates) {
    out[rest.name] = { ...rest, samples: [...(live[rest.name]?.samples ?? []).slice(-(LIVE_POINTS - 1)), { ts, rxBps, txBps }] };
  }
  return out;
}

/** Load everything once and subscribe to changes. */
export async function start() {
  const set = useApp.setState;
  const load = <K extends keyof State>(key: K, cmd: string) => async () => {
    try {
      const v = await call<State[K]>(cmd);
      set({ [key]: v } as Pick<State, K>);
    } catch (e) {
      useApp.getState().toast("error", toAppError(e).message);
    }
  };
  // Bursts of events collapse into one reload.
  const soon = (fn: () => Promise<void>) => {
    let timer: number | undefined;
    return () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => void fn(), 120);
    };
  };
  const devices = load("devices", "devices_list");
  const groups = load("groups", "groups_list");
  const monitors = load("monitors", "monitors_list");
  const net = load("net", "network_state");
  const info = load("info", "app_info");

  on<Settings>("settings", (settings) => set({ settings }));
  on("network", soon(async () => void (await Promise.all([net(), info(), devices()]))));
  on("devices", soon(async () => void (await Promise.all([devices(), groups(), info()]))));
  on("monitors", soon(monitors));
  on<Connectivity>("connectivity", (connectivity) => set({ connectivity }));
  on<DiscoveryProgress>("discovery", (discovery) => set({ discovery }));
  on<BandwidthUpdate[]>("bandwidth", (u) => set((s) => ({ live: applyBandwidth(s.live, u) })));
  try {
    set({ settings: await call<Settings>("settings_get") });
  } catch (e) {
    set({ fatal: toAppError(e).message });
    return;
  }
  await Promise.all([net(), info(), devices(), groups(), monitors(), load("connectivity", "connectivity_get")(), load("live", "bandwidth_live")()]);
  set({ ready: true });
}
