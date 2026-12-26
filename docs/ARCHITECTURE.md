# Architecture

BakuNet is a Tauri 2 app. Rust does all the work and holds all the state. The React interface displays it and sends commands.

```
┌───────────────────────────── window (React) ─────────────────────────────┐
│  pages/ ── components/ ── store.ts, lib/useQuery.ts ── lib/api.ts        │
└──────────────┬──────────────────────────────────────────▲────────────────┘
        commands (allow-listed)                         events
┌──────────────▼──────────────────────────────────────────┴────────────────┐
│ src-tauri                                                                │
│  commands.rs    validates input, calls the modules below                 │
│  core.rs        shared state, jobs, network and sleep detection          │
│  discovery ─► reconcile ─► db      monitor   bandwidth   connectivity    │
│  identify       events (history, notifications)   integrations   reports │
└──────────────┬───────────────────────────┬───────────────────────────────┘
        crates/netcore                 SQLite, credential manager
```

## Parts

**`crates/netcore`** talks to the network: interfaces, neighbor tables, ICMP, traceroute, TCP, DNS, mDNS, SSDP, and the rules for what may be scanned. It knows nothing about Tauri or the database. Platform differences live here, behind the same functions.

**`src-tauri`** is the application.

- `core.rs` owns the state that tasks share. It reports to the interface through the `EventSink` trait, so tests run without a window.
- `discovery.rs` collects *sightings*. `reconcile.rs` turns them into devices in one database transaction. It matches by MAC address, then by announced name, then by IP address, and decides what counts as new, changed or gone.
- `identify.rs` classifies devices and always returns the certainty and the evidence.
- `monitor.rs` runs checks with a shared concurrency limit, and `events.rs` decides which events become notifications.
- `integrations/` holds the read-only adapters.

**`src`** is the interface. `store.ts` keeps what several pages need and refreshes it on events. `lib/useQuery.ts` loads what one page needs. `lib/topology.ts` builds the map from facts as a pure function.

## Design decisions

- **Refreshes follow events.** The backend sends an event when something changed. The interface then reloads just that.
- **Jobs can be cancelled.** Discovery and diagnostics register a job, and the interface cancels it by id.
- **Time series are rolled up.** Single checks are kept for 14 days by default, hourly summaries for a year. Queries return about 160 points, whatever the period.
- **Networks are separate.** Devices, ranges and private monitors belong to one network, identified by its gateway.
- **Absence is a value.** Optional fields stay optional from the probe to the screen, where they appear as "n/a" with a reason.

## Data

SQLite in WAL mode, with foreign keys on. Migrations are the numbered files in `src-tauri/src/db`, applied in order and tracked in `user_version`. A database from a newer version is refused, not modified. Backups use SQLite's online backup.

## Security boundaries

`src-tauri/capabilities/main.json` lists every command the window may call, and a test checks that it matches the code. See [SECURITY.md](../SECURITY.md).
