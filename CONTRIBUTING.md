# Contributing

Thank you for helping. Bug reports, documentation, translations, provider feeds and plugins are as welcome as code.

- **Questions and ideas:** [Discussions](https://github.com/Domin-Studio/Monitorly/discussions)
- **Bugs:** [Issues](https://github.com/Domin-Studio/Monitorly/issues). Search first, and include the version and the log lines around the
  problem. Remove tokens and passwords.
- **Security problems:** not as an issue. See [SECURITY.md](SECURITY.md).

For anything larger than a small fix, open an issue before you start, so that nobody works for nothing.

## Set up

You need Rust 1.90 or newer, Node.js 24 or newer, and [pnpm](https://pnpm.io). Nothing else has to be installed; the default database is
SQLite.

```sh
git clone https://github.com/Domin-Studio/Monitorly && cd Monitorly
(cd apps/dashboard && pnpm install && pnpm build)
cargo run -p monitorly-server        # http://localhost:8080, data in ./data
```

To work on the dashboard, run `pnpm dev` in `apps/dashboard` beside the server. `pnpm dev:mock` needs no server and shows example data.

[docs/architecture.md](docs/architecture.md) explains how the parts fit together.

## Test

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd apps/dashboard && pnpm lint && pnpm check && pnpm test && pnpm test:e2e
```

The integration tests of the server use SQLite unless you name another database. Each test creates a database of its own there:

```sh
MONITORLY_TEST_DATABASE_URL=postgres://user:password@localhost/test cargo test -p monitorly-server
```

`pnpm test:server` goes through setup, a first monitor, an outage and a status page in a real browser against a real server.

CI runs all of this on Linux and Windows and with all supported databases.

## What a change needs

- **A test** that fails without it, for bugs and for new behaviour.
- **Documentation** in `docs/` when something visible changes, and `docs/openapi.yaml` when the API changes; a test compares it with the
  server.
- **A line in [CHANGELOG.md](CHANGELOG.md)** under "Unreleased".
- **SQL that works on all four databases.** See [ADR 0003](docs/adr/0003-portable-sql.md).
- **A migration** instead of a changed one, once a version has been released with it.
- **A reason for every new dependency.** `cargo deny check` looks at licences and known problems.

Keep changes small and separate. Commit messages say in the first line what changes, as an instruction: "Retry failed deliveries after a
restart".

By contributing you agree that your work is published under the [Apache License 2.0](LICENSE).

## Add a provider

If the provider has a Statuspage, RSS or Atom feed, it is one entry in [`crates/providers/src/catalogue.rs`](crates/providers/src/catalogue.rs).
Check that the feed is public and may be fetched every few minutes.

## Write a plugin

Plugins do not have to be part of this repository. See [plugin development](docs/plugin-development.md).
