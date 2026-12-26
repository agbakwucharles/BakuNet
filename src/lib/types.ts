// Mirrors the serde types in src-tauri/src/models.rs and crates/netcore.

export interface AppError {
  kind: string;
  message: string;
}
export type Certainty = "unknown" | "inferred" | "reported" | "confirmed";
export type DeviceStatus = "online" | "uncertain" | "offline" | "unknown";

export interface IfAddr {
  ip: string;
  prefix: number;
  netmask: string;
}
export interface Iface {
  index: number;
  name: string;
  label: string;
  kind: "ethernet" | "wifi" | "vpn" | "cellular" | "bridge" | "virtual" | "loopback" | "other";
  mac: string | null;
  macHidden: boolean;
  ipv4: IfAddr[];
  ipv6: IfAddr[];
  up: boolean;
  isDefault: boolean;
  gateway: string | null;
  gatewayV6: string | null;
  gatewayMac: string | null;
  dns: string[];
  speedBps: number | null;
  mtu: number | null;
  discoverable: boolean;
}
export interface Network {
  id: string;
  name: string;
  gatewayIp: string | null;
  gatewayMac: string | null;
  cidr: string;
  lastSeen: number;
}
export interface Range {
  id: string;
  networkId: string;
  cidr: string;
  label: string;
  enabled: boolean;
  authorizedAt: number;
}
export interface NetworkState {
  interfaces: Iface[];
  active: Iface | null;
  network: Network | null;
  ranges: Range[];
  suggested: string | null;
  discovering: boolean;
}
export interface Address {
  ip: string;
  current: boolean;
  firstSeen: number;
  lastSeen: number;
}
export interface DeviceService {
  name: string;
  port: number;
  source: string;
  detail: string;
  lastSeen: number;
}
export interface Device {
  id: string;
  networkId: string;
  name: string;
  hostname: string | null;
  mac: string | null;
  macRandomized: boolean;
  vendor: string | null;
  model: string | null;
  category: string;
  categoryCertainty: Certainty;
  categoryEvidence: string;
  os: string | null;
  osCertainty: Certainty;
  icon: string | null;
  groupId: string | null;
  recognized: boolean;
  favorite: boolean;
  archived: boolean;
  manual: boolean;
  isSelf: boolean;
  isGateway: boolean;
  notes: string;
  notify: "default" | "muted" | "always";
  webUrl: string | null;
  sshPort: number | null;
  status: DeviceStatus;
  firstSeen: number;
  lastSeen: number | null;
  iface: string | null;
  sources: string[];
  tags: string[];
  addresses: Address[];
  services: DeviceService[];
  avgLatencyMs: number | null;
  lastLatencyMs: number | null;
}
export type DevicePatch = Partial<
  Pick<Device, "name" | "category" | "notes" | "recognized" | "favorite" | "archived" | "notify" | "icon" | "groupId" | "webUrl" | "sshPort" | "tags">
>;
export interface Group {
  id: string;
  name: string;
  collapsed: boolean;
}
export type MonitorKind = "icmp" | "tcp" | "http" | "dns";
export interface MonitorOptions {
  expectedStatus: string;
  method: string;
  bodyContains: string;
  allowInvalidCert: boolean;
  dnsName: string;
  dnsType: string;
  expectClosed: boolean;
  pingCount: number;
  preset: string;
}
export interface MonitorInput {
  id: string | null;
  name: string;
  kind: MonitorKind;
  target: string;
  port: number | null;
  deviceId: string | null;
  enabled: boolean;
  intervalSecs: number;
  timeoutMs: number;
  retries: number;
  failThreshold: number;
  options: MonitorOptions;
}
export interface Monitor extends Omit<MonitorInput, "id"> {
  id: string;
  networkId: string | null;
  status: "pending" | "up" | "degraded" | "down";
  statusSince: number | null;
  failures: number;
  lastCheck: number | null;
  lastOk: number | null;
  lastMs: number | null;
  lastDetail: string;
  certExpires: number | null;
  uptime24h: number | null;
  uptime30d: number | null;
}
export interface Bucket {
  ts: number;
  total: number;
  ok: number;
  avgMs: number | null;
  minMs: number | null;
  maxMs: number | null;
}
export interface Outage {
  id: string;
  subject: string;
  monitorId: string | null;
  label: string;
  startedAt: number;
  endedAt: number | null;
  reason: string;
}
export interface NetEvent {
  id: number;
  ts: number;
  kind: string;
  severity: "info" | "warning" | "error";
  deviceId: string | null;
  monitorId: string | null;
  title: string;
  detail: string;
}
export interface NotificationRecord {
  id: number;
  ts: number;
  kind: string;
  title: string;
  body: string;
  outcome: string;
}
export interface BandwidthSample {
  ts: number;
  rxBps: number;
  txBps: number;
}
export interface IfaceLive {
  name: string;
  rxTotal: number;
  txTotal: number;
  sessionRx: number;
  sessionTx: number;
  peakRxBps: number;
  peakTxBps: number;
  utilizationPct: number | null;
  samples: BandwidthSample[];
}
export type BandwidthUpdate = Omit<IfaceLive, "samples"> & BandwidthSample;
export interface BandwidthPoint {
  ts: number;
  rxBytes: number;
  txBytes: number;
  rxPeakBps: number;
  txPeakBps: number;
}
export interface UsageRow extends Omit<BandwidthPoint, "ts"> {
  period: string;
}
export interface Leg {
  ok: boolean | null;
  ms: number | null;
  detail: string;
  down: boolean;
}
export interface Connectivity {
  ts: number | null;
  gateway: Leg;
  dns: Leg;
  internet: Leg;
}
export interface Widget {
  id: string;
  visible: boolean;
  span: number;
}
export interface Settings {
  onboarded: boolean;
  theme: "dark" | "light" | "system";
  preferredInterface: string;
  autoDiscovery: boolean;
  discoveryIntervalMins: number;
  fullSweepEvery: number;
  discoveryConcurrency: number;
  discoveryTimeoutMs: number;
  offlineAfterMisses: number;
  useMdns: boolean;
  useSsdp: boolean;
  useTcpFallback: boolean;
  monitorIntervalSecs: number;
  monitorTimeoutMs: number;
  monitorFailThreshold: number;
  monitorRetries: number;
  monitorConcurrency: number;
  bandwidthIntervalSecs: number;
  bandwidthUnit: "bits" | "bytes";
  utilizationAlertPct: number;
  internetCheck: boolean;
  internetIntervalSecs: number;
  internetEndpoints: string[];
  dnsCheckName: string;
  publicIpConsent: boolean;
  publicIpUrl: string;
  notifications: boolean;
  notifyKinds: Record<string, boolean>;
  notifyCooldownMins: number;
  quietHours: boolean;
  quietStart: string;
  quietEnd: string;
  certWarnDays: number;
  rawRetentionDays: number;
  historyRetentionDays: number;
  eventRetentionDays: number;
  pingCount: number;
  pingIntervalMs: number;
  diagTimeoutMs: number;
  traceMaxHops: number;
  portConcurrency: number;
  portRate: number;
  sshUsername: string;
  logLevel: "error" | "warn" | "info" | "debug";
  dashboard: Widget[];
}
export interface AppInfo {
  version: string;
  os: string;
  icmpError: string | null;
  macHidden: boolean;
  macNote: string | null;
}
export interface DiscoveryProgress {
  phase: "idle" | "sweep" | "reachability" | "names";
  done?: number;
  total?: number;
  found?: number;
}
export interface DiscoverySummary {
  scanned: number;
  responded: number;
  newDevices: number;
  warnings: string[];
}
export interface DiscoveryRun {
  id: number;
  startedAt: number;
  finishedAt: number;
  mode: string;
  scanned: number;
  responded: number;
  newDevices: number;
  outcome: string;
}
export interface TopoLink {
  id: string;
  source: string;
  target: string;
  label: string;
  medium: string;
  provenance: "manual" | "lldp";
}
export interface Position {
  id: string;
  x: number;
  y: number;
}
export interface PingStats {
  sent: number;
  received: number;
  lossPct: number;
  minMs: number | null;
  avgMs: number | null;
  maxMs: number | null;
  jitterMs: number | null;
}
export type PingOutcome =
  | { status: "reply"; from: string; ms: number; ttl: number | null }
  | { status: "ttl_expired"; from: string; ms: number }
  | { status: "unreachable"; from: string | null; reason: string }
  | { status: "timeout" };
export interface Hop {
  ttl: number;
  addrs: string[];
  rtts: (number | null)[];
  reached: boolean;
  note: string | null;
}
export interface DnsLookup {
  server: string;
  query: string;
  ms: number;
  answers: { name: string; type: string; ttl: number; value: string }[];
  empty_reason: string | null;
}
export type ConnectResult = { state: "open"; ms: number } | { state: "closed"; ms: number } | { state: "indeterminate"; reason: string };
export type PortResult = { port: number; service: string | null } & ConnectResult;
export interface Snapshot {
  ts: number;
  name: string | null;
  description: string | null;
  uptimeSecs: number | null;
  interfaces: {
    index: number;
    name: string;
    alias: string | null;
    up: boolean;
    speedBps: number | null;
    rxBytes: number | null;
    txBytes: number | null;
    rxBps: number | null;
    txBps: number | null;
  }[];
  clients: { ip: string; mac: string; hostname: string | null }[];
  leases: { ip: string; mac: string; hostname: string | null; expiresSecs: number | null }[];
  neighbors: { localPort: string; remoteName: string | null; remotePort: string | null; remoteMac: string | null }[];
  macPorts: { mac: string; port: string }[];
  unavailable: string[];
}
export interface Integration {
  id: string;
  name: string;
  kind: "snmp" | "openwrt";
  host: string;
  port: number;
  config: Record<string, unknown>;
  enabled: boolean;
  intervalSecs: number;
  lastSync: number | null;
  lastError: string | null;
  hasSecret: boolean;
  data: Snapshot | null;
}
