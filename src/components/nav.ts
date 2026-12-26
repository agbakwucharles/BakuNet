import { Activity, FileText, Gauge, LayoutDashboard, ListTree, MonitorSmartphone, Plug, Settings, Share2, Stethoscope, type LucideIcon } from "lucide-react";
import type { Page } from "@/store";

export const NAV: { page: Page; label: string; icon: LucideIcon }[] = [
  { page: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { page: "map", label: "Network Map", icon: Share2 },
  { page: "devices", label: "Devices", icon: MonitorSmartphone },
  { page: "bandwidth", label: "Bandwidth", icon: Gauge },
  { page: "monitoring", label: "Monitoring", icon: Activity },
  { page: "diagnostics", label: "Diagnostics", icon: Stethoscope },
  { page: "events", label: "Network Events", icon: ListTree },
  { page: "integrations", label: "Integrations", icon: Plug },
  { page: "reports", label: "Reports", icon: FileText },
  { page: "settings", label: "Settings", icon: Settings },
];

export const isMac = /Mac/.test(navigator.userAgent);
export const mod = isMac ? "⌘" : "Ctrl+";
