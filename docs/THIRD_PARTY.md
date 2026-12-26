# Third-party software

BakuNet is MIT licensed. The app is built from the packages below and what they depend on. `Cargo.lock` and `yarn.lock` pin the exact versions.

The full list, with every license text, comes from:

```sh
node scripts/licenses.mjs > THIRD_PARTY_LICENSES.txt
```

The release workflow attaches this file to each release. It covers all supported systems, so it lists some packages that a single installer does not contain.

## Direct dependencies

| Package | Used for | License |
| --- | --- | --- |
| Tauri and its dialog, notification, opener and single-instance plugins | Desktop shell | MIT or Apache-2.0 |
| Tokio, tokio-util, futures, async-trait | Async runtime | MIT, or MIT or Apache-2.0 |
| rusqlite, with SQLite | Database | MIT, public domain |
| keyring, zeroize | Credentials | MIT or Apache-2.0 |
| hickory-resolver, mdns-sd | DNS, mDNS | MIT or Apache-2.0 |
| netdev, sysinfo, socket2, libc, windows-sys | System network interfaces | MIT, or MIT or Apache-2.0 |
| reqwest, rustls, x509-parser | HTTP, TLS, certificates | MIT or Apache-2.0, rustls also ISC |
| snmp2 | SNMP | MIT or Apache-2.0 |
| React, React Flow, Recharts, Radix UI, Zustand | Interface | MIT |
| Tailwind CSS, tailwind-merge, clsx, class-variance-authority | Styling | MIT, Apache-2.0 |
| Lucide | Icons | ISC |

The components in `src/components/ui` follow the design of [shadcn/ui](https://ui.shadcn.com) (MIT).

## Licenses with extra conditions

- **MPL-2.0:** `cssparser`, `cssparser-macros`, `dtoa-short`, `selectors` and `option-ext`, which Tauri uses. BakuNet does not modify them. Their source is on [crates.io](https://crates.io).
- **CDLA-Permissive-2.0:** `webpki-root-certs`, a list of certificate authorities.
- **Unicode-3.0:** the ICU4X data packages.

No dependency is available only under the GPL, LGPL or AGPL.

## Vendor table

`crates/netcore/data/oui.tsv` maps MAC prefixes to manufacturers. It is derived from the public IEEE registry through the [oui-data](https://www.npmjs.com/package/oui-data) package, © silverwind, BSD-2-Clause. The license is in `crates/netcore/data/LICENSE`. `scripts/update-oui.mjs` recreates the table.
