import { Boxes, Camera, Car, CircleHelp, Cpu, Gamepad2, HardDrive, House, Laptop, Lightbulb, MonitorSmartphone, Network, Printer, Router, Server, Smartphone, Speaker, Thermometer, Tv, Watch, Wifi, type LucideIcon } from "lucide-react";

const CATEGORY_ICONS: Record<string, LucideIcon> = {
  router: Router,
  switch: Network,
  access_point: Wifi,
  computer: Laptop,
  server: Server,
  mobile: Smartphone,
  tv: Tv,
  iot: Lightbulb,
  vm: Boxes,
  printer: Printer,
  unknown: CircleHelp,
};

/** Icons a person can choose. Names are stored, so do not rename them. */
export const CUSTOM_ICONS: Record<string, LucideIcon> = {
  router: Router,
  switch: Network,
  wifi: Wifi,
  laptop: Laptop,
  desktop: MonitorSmartphone,
  server: Server,
  storage: HardDrive,
  phone: Smartphone,
  watch: Watch,
  tv: Tv,
  speaker: Speaker,
  game: Gamepad2,
  camera: Camera,
  light: Lightbulb,
  thermostat: Thermometer,
  home: House,
  car: Car,
  board: Cpu,
  printer: Printer,
  vm: Boxes,
};

export function DeviceIcon({ category, icon, className = "size-4" }: { category: string; icon?: string | null; className?: string }) {
  const I = (icon && CUSTOM_ICONS[icon]) || CATEGORY_ICONS[category] || CircleHelp;
  return <I className={className} aria-hidden />;
}
