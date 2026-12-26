# Security policy

## Report a vulnerability

Please do not open a public issue. Use **Security → Report a vulnerability** on the GitHub repository, which starts a private conversation with the maintainers. Include the version, the system, the steps, and what an attacker could gain.

We aim to reply within a week. Fixes go into the latest release. Older versions are not patched.

## What BakuNet protects

| Area | Approach |
| --- | --- |
| Interface | The window may only call BakuNet's own commands, listen to events, and set the title bar theme. It has no direct file, shell or network access. A content security policy blocks remote code. |
| Input | Every command validates its arguments in Rust. Addresses are parsed before use, and no shell is ever started. |
| Scanning | Needs a range that the user confirmed, at most 4,096 addresses. Public ranges are refused unless this computer is directly attached to them. Port checks need a confirmation for each host. |
| Credentials | Stored in Keychain, Windows Credential Manager or Secret Service. The interface can set them but never read them back. |
| Logs | Kept on this computer, limited in size, with credentials masked. |
| Device data | Names and descriptions from the network are treated as untrusted text. Report files escape them for HTML and CSV. |
| Privileges | Runs as a normal user and never asks for administrator rights. |

## Known limits

- The database is not encrypted. Anyone who can read your user files can read your device inventory. Use full-disk encryption.
- SNMPv2c, and OpenWrt without HTTPS, send credentials unencrypted. The app says so where you choose them.
- Release files are not signed yet. See [docs/INSTALLATION.md](docs/INSTALLATION.md#signing).
