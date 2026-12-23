# Security

## Report a vulnerability

Please do not open a public issue. Use
[**Report a vulnerability**](https://github.com/Domin-Studio/Monitorly/security/advisories/new) on GitHub. Only the maintainers can read it.

Describe what an attacker can do, what they need for it, and how to reproduce it. A proof of concept helps. Use only your own installation;
do not test other people's.

We aim to answer within a week, and to publish a fix together with an advisory. You are named in it if you like.

## Supported versions

Only the newest release receives fixes. Before version 1.0 there are no separate maintenance branches.

## What counts

In particular:

- Reading or changing data of another organisation, or doing something without the role or token scope for it.
- Getting a stored secret out through the API, logs, messages or history.
- Making the server connect to a private or metadata address without an administrator's approval.
- Running something on an agent's host that its own configuration does not allow.
- Leaving the plugin sandbox, or using a permission that was not granted.
- Script injection through a status page, a monitor name, a check result or a provider feed.

Known limits, which are not vulnerabilities:

- **Editors can use secrets.** They cannot read them, but can create a monitor that sends one to a server of their own. Give the editor role to
  people you trust with that.
- **Instance administrators are trusted completely.** They install plugins and can read the database.
- **The master key decides.** Whoever has both the database and the master key can decrypt every stored secret. Keep them apart in backups.
- **The Windows installers check the SHA-256 checksum, not the signature** of what they download. The agent verifies signatures when it updates
  itself. Verify by hand if you need it for the first installation; see [installation](docs/installation.md).

## How releases are protected

Binaries are built on GitHub, listed in `SHA256SUMS`, and the list is signed with an Ed25519 key. Build provenance is attested. The public keys
are part of the source: release key in the installers and the agent, plugin key in the server.

[docs/architecture.md](docs/architecture.md#security-boundaries) describes the boundaries inside Monitorly.
