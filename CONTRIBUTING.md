# Contributing

Bug reports, device compatibility reports and pull requests are welcome.

## Before you start

- For anything larger than a fix, open an issue first so we can agree on the approach.
- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) explains setup and tests. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains where code belongs.

## Rules that do not bend

1. **No made-up data.** A value that was not measured is shown as unavailable, with the reason. Guesses are labeled as inferred and carry their evidence.
2. **Nothing is scanned without a confirmed range.** All discovery goes through `Core::authorized_scope`.
3. **Nothing is sent to the internet without consent.** New external requests need a setting that is off by default and a line in the README's privacy table.
4. **No exploits, credential testing, stealth scanning or evasion.** Integrations only read, and only with credentials the user entered.
5. **No elevated privileges.** If a feature needs them, it degrades with an explanation instead.
6. **Secrets stay in the credential manager.** Never in SQLite, logs, errors, reports or test fixtures.

## Pull requests

Run these first. CI runs the same checks.

```sh
yarn typecheck && yarn lint && yarn test && yarn build
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Keep each pull request to one change and add a test for it. Tests must not touch any network other than loopback. If you changed platform code, say which systems you ran it on.

By contributing you agree that your work is released under the MIT license, and you agree to the [code of conduct](CODE_OF_CONDUCT.md).
