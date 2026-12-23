# Plugins

These plugins are maintained together with Monitorly and serve as examples for your own.

| Directory | Provides |
|---|---|
| [activitypub](activitypub) | Monitor for Mastodon and other fediverse servers |
| [error-budget](error-budget) | Dashboard widget, status page component, automation step, event handling |
| [github-actions](github-actions) | Monitor for GitHub Actions workflows |
| [github-issues](github-issues) | Automation steps that open and close issues |
| [http-auth](http-auth) | Sign-in against your own HTTP endpoint |
| [matrix](matrix) | Notification channel |
| [slack-status](slack-status) | Provider feed |

Run the unit tests with `cargo test` in this directory. They are ordinary native tests. To build packages:

```sh
rustup target add wasm32-unknown-unknown
scripts/build-plugins.sh            # or scripts/build-plugins.ps1; add names to build only some
```

The packages end up in `target/packages` and `marketplace/index.json` is updated. See
[docs/plugin-development.md](../docs/plugin-development.md) for the full guide.
