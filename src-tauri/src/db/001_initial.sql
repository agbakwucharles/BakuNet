CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;

CREATE TABLE networks (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, gateway_ip TEXT, gateway_mac TEXT, cidr TEXT NOT NULL,
  first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL
);
CREATE TABLE ranges (
  id TEXT PRIMARY KEY,
  network_id TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
  cidr TEXT NOT NULL, label TEXT NOT NULL DEFAULT '', enabled INTEGER NOT NULL DEFAULT 1,
  authorized_at INTEGER NOT NULL,
  UNIQUE (network_id, cidr)
);
CREATE TABLE groups (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE CHECK (length(name) > 0), collapsed INTEGER NOT NULL DEFAULT 0);

CREATE TABLE devices (
  id TEXT PRIMARY KEY,
  network_id TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
  name TEXT NOT NULL DEFAULT '', hostname TEXT, mac TEXT, vendor TEXT, model TEXT,
  category TEXT NOT NULL DEFAULT 'unknown', category_certainty TEXT NOT NULL DEFAULT 'unknown', category_evidence TEXT NOT NULL DEFAULT '',
  os TEXT, os_certainty TEXT NOT NULL DEFAULT 'unknown',
  icon TEXT, group_id TEXT REFERENCES groups(id) ON DELETE SET NULL,
  recognized INTEGER NOT NULL DEFAULT 0, favorite INTEGER NOT NULL DEFAULT 0, archived INTEGER NOT NULL DEFAULT 0,
  manual INTEGER NOT NULL DEFAULT 0, is_self INTEGER NOT NULL DEFAULT 0, is_gateway INTEGER NOT NULL DEFAULT 0,
  notes TEXT NOT NULL DEFAULT '', notify TEXT NOT NULL DEFAULT 'default', web_url TEXT, ssh_port INTEGER,
  status TEXT NOT NULL DEFAULT 'unknown', misses INTEGER NOT NULL DEFAULT 0,
  first_seen INTEGER NOT NULL, last_seen INTEGER, iface TEXT, sources TEXT NOT NULL DEFAULT '[]', last_latency REAL
);
CREATE UNIQUE INDEX idx_devices_mac ON devices(network_id, mac) WHERE mac IS NOT NULL;
CREATE INDEX idx_devices_group ON devices(group_id);
CREATE TABLE device_addrs (
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  ip TEXT NOT NULL, current INTEGER NOT NULL DEFAULT 1, first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL,
  PRIMARY KEY (device_id, ip)
) WITHOUT ROWID;
CREATE INDEX idx_addrs_ip ON device_addrs(ip) WHERE current = 1;
CREATE TABLE device_tags (
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE, tag TEXT NOT NULL, PRIMARY KEY (device_id, tag)
) WITHOUT ROWID;
CREATE TABLE device_services (
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  source TEXT NOT NULL, name TEXT NOT NULL, port INTEGER NOT NULL, detail TEXT NOT NULL DEFAULT '', last_seen INTEGER NOT NULL,
  PRIMARY KEY (device_id, source, name, port)
) WITHOUT ROWID;
CREATE TABLE reach (
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  ts INTEGER NOT NULL, status TEXT NOT NULL, latency REAL,
  PRIMARY KEY (device_id, ts)
) WITHOUT ROWID;
CREATE INDEX idx_reach_ts ON reach(ts);
CREATE TABLE discovery_runs (
  id INTEGER PRIMARY KEY, network_id TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
  started_at INTEGER NOT NULL, finished_at INTEGER NOT NULL, mode TEXT NOT NULL,
  scanned INTEGER NOT NULL, responded INTEGER NOT NULL, new_devices INTEGER NOT NULL, outcome TEXT NOT NULL
);
CREATE INDEX idx_runs_started ON discovery_runs(started_at);

CREATE TABLE monitors (
  id TEXT PRIMARY KEY, name TEXT NOT NULL CHECK (length(name) > 0),
  kind TEXT NOT NULL CHECK (kind IN ('icmp','tcp','http','dns')),
  target TEXT NOT NULL, port INTEGER,
  device_id TEXT REFERENCES devices(id) ON DELETE CASCADE,
  network_id TEXT REFERENCES networks(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL, interval_secs INTEGER NOT NULL, timeout_ms INTEGER NOT NULL,
  retries INTEGER NOT NULL, fail_threshold INTEGER NOT NULL, options TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending', status_since INTEGER, failures INTEGER NOT NULL DEFAULT 0,
  last_check INTEGER, last_ok INTEGER, last_ms REAL, last_detail TEXT NOT NULL DEFAULT '', cert_expires INTEGER,
  created_at INTEGER NOT NULL
);
CREATE INDEX idx_monitors_device ON monitors(device_id);
CREATE TABLE checks (
  monitor_id TEXT NOT NULL REFERENCES monitors(id) ON DELETE CASCADE,
  ts INTEGER NOT NULL, ok INTEGER NOT NULL, ms REAL, loss REAL, detail TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (monitor_id, ts)
) WITHOUT ROWID;
CREATE INDEX idx_checks_ts ON checks(ts);
CREATE TABLE checks_hourly (
  monitor_id TEXT NOT NULL REFERENCES monitors(id) ON DELETE CASCADE,
  hour INTEGER NOT NULL, total INTEGER NOT NULL, ok INTEGER NOT NULL,
  sum_ms REAL NOT NULL, n_ms INTEGER NOT NULL, min_ms REAL, max_ms REAL,
  PRIMARY KEY (monitor_id, hour)
) WITHOUT ROWID;
CREATE INDEX idx_checks_hourly ON checks_hourly(hour);
-- subject is 'monitor', 'internet', 'gateway' or 'dns'
CREATE TABLE outages (
  id TEXT PRIMARY KEY, subject TEXT NOT NULL, monitor_id TEXT REFERENCES monitors(id) ON DELETE CASCADE,
  started_at INTEGER NOT NULL, ended_at INTEGER, reason TEXT NOT NULL DEFAULT ''
);
CREATE INDEX idx_outages_started ON outages(started_at);
CREATE INDEX idx_outages_monitor ON outages(monitor_id, started_at);
CREATE TABLE connectivity (
  ts INTEGER PRIMARY KEY, gateway_ok INTEGER, gateway_ms REAL, dns_ok INTEGER, dns_ms REAL, internet_ok INTEGER, internet_ms REAL
);

CREATE TABLE events (
  id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, kind TEXT NOT NULL, severity TEXT NOT NULL,
  device_id TEXT REFERENCES devices(id) ON DELETE SET NULL, monitor_id TEXT REFERENCES monitors(id) ON DELETE SET NULL,
  title TEXT NOT NULL, detail TEXT NOT NULL DEFAULT ''
);
CREATE INDEX idx_events_ts ON events(ts);
CREATE INDEX idx_events_device ON events(device_id, ts);
CREATE TABLE notifications (
  id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, kind TEXT NOT NULL, dedupe TEXT NOT NULL,
  title TEXT NOT NULL, body TEXT NOT NULL, outcome TEXT NOT NULL
);
CREATE INDEX idx_notifications_ts ON notifications(ts);
CREATE INDEX idx_notifications_dedupe ON notifications(dedupe, ts);

CREATE TABLE bw_minute (
  iface TEXT NOT NULL, ts INTEGER NOT NULL, rx INTEGER NOT NULL, tx INTEGER NOT NULL, rx_peak REAL NOT NULL, tx_peak REAL NOT NULL,
  PRIMARY KEY (iface, ts)
) WITHOUT ROWID;
CREATE TABLE bw_hour (
  iface TEXT NOT NULL, ts INTEGER NOT NULL, rx INTEGER NOT NULL, tx INTEGER NOT NULL, rx_peak REAL NOT NULL, tx_peak REAL NOT NULL,
  PRIMARY KEY (iface, ts)
) WITHOUT ROWID;

CREATE TABLE topo_positions (
  network_id TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE, node_id TEXT NOT NULL, x REAL NOT NULL, y REAL NOT NULL,
  PRIMARY KEY (network_id, node_id)
) WITHOUT ROWID;
CREATE TABLE integrations (
  id TEXT PRIMARY KEY, name TEXT NOT NULL CHECK (length(name) > 0), kind TEXT NOT NULL, host TEXT NOT NULL, port INTEGER NOT NULL,
  config TEXT NOT NULL, enabled INTEGER NOT NULL, interval_secs INTEGER NOT NULL,
  has_secret INTEGER NOT NULL DEFAULT 0, last_sync INTEGER, last_error TEXT, data TEXT
);
CREATE TABLE topo_links (
  id TEXT PRIMARY KEY, network_id TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
  source TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE, target TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  label TEXT NOT NULL DEFAULT '', medium TEXT NOT NULL DEFAULT 'ethernet',
  provenance TEXT NOT NULL CHECK (provenance IN ('manual','lldp')),
  integration_id TEXT REFERENCES integrations(id) ON DELETE CASCADE,
  CHECK (source <> target)
);
CREATE INDEX idx_links_network ON topo_links(network_id);
CREATE TABLE integration_traffic (
  integration_id TEXT NOT NULL REFERENCES integrations(id) ON DELETE CASCADE,
  if_index INTEGER NOT NULL, ts INTEGER NOT NULL, rx_bps REAL NOT NULL, tx_bps REAL NOT NULL,
  PRIMARY KEY (integration_id, if_index, ts)
) WITHOUT ROWID;
