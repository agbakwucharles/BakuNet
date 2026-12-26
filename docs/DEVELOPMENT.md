# Development

## Set up

Install Rust 1.95 or later, Node.js 22 or later, Yarn 1, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). On Debian or Ubuntu:

```sh
sudo apt install libwebkit2gtk-4.1-dev build-essential curl file libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

Then:

```sh
yarn install
yarn tauri dev
```

Rust compiles against `dist`, so run `yarn build` once before running `cargo` commands on their own.

## Checks

| Command | What it covers |
| --- | --- |
| `yarn typecheck`, `yarn lint`, `yarn test` | Interface |
| `cargo test --workspace` | Backend. Uses only loopback. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Backend lint |
| `cargo clippy -p bakunet-netcore --target x86_64-pc-windows-msvc` | Type checks the Windows network code from any system, after `rustup target add`. The same works for `x86_64-unknown-linux-gnu`. |
| `yarn e2e` | The real interface against the real backend |
| `scripts/test-snmp.sh` | SNMP against a temporary `snmpd` on loopback |

### End-to-end tests

```sh
yarn build
cargo build -p bakunet --features devbridge --example devbridge
npx playwright-core install chromium
yarn e2e
```

`devbridge` runs the backend without a window and serves the interface over loopback HTTP, so a browser can drive it. It is an example target behind a feature flag and is never part of a release. The test starts its own web and TCP servers and never scans a network. Set `BAKUNET_SHOTS` to a folder to keep screenshots.

To look around by hand, run `cargo run -p bakunet --features devbridge --example devbridge -- /tmp/bakunet-data` and open the address it prints. File dialogs do not work there.

### Try the network code

```sh
cargo run -p bakunet-netcore --example probe -- ifaces
cargo run -p bakunet-netcore --example probe -- ping 127.0.0.1
```

Run it without arguments to list the commands. Use it only on networks you administer.

## Add a command

1. Write it in `src-tauri/src/commands.rs`, and validate its input there.
2. Add it to `command_list.rs`, to `lib.rs`, and as `allow-<name>` to `capabilities/main.json`. A test fails if one is missing.
3. Add its types to `src/lib/types.ts`.

## Add a setting

Add the field, its default and its limits to `settings.rs`, then to `Settings` in `src/lib/types.ts`. Older configurations pick up the default.

## Update the vendor table

See the header of `scripts/update-oui.mjs`.

## Release

1. Update the version in `Cargo.toml` and `package.json`, and update `CHANGELOG.md`.
2. Push a tag such as `v0.1.0`. The release workflow builds the installers and creates a draft release with checksums.
3. Install each file on a clean system before you publish the draft.
