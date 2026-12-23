# Releasing

For maintainers.

## Server, agent and command line client

1. Make sure that CI is green on `main`.
2. Set the version in `Cargo.toml` (`[workspace.package]`) and `apps/dashboard/package.json`, and run `cargo check` to update `Cargo.lock`.
3. In `CHANGELOG.md`, rename "Unreleased" to `## [1.2.3] - YYYY-MM-DD` and start a new "Unreleased" section.
4. Commit, then tag and push:

   ```sh
   git tag -a v1.2.3 -m "Monitorly 1.2.3" && git push origin main v1.2.3
   ```

The [release workflow](../.github/workflows/release.yml) refuses a tag that does not match the version or the changelog. It then builds the
programs and images, signs `SHA256SUMS`, attests where the files come from, tags the images and creates the release with the text from the
changelog. A version such as `1.2.3-rc.1` becomes a pre-release and does not move `latest`.

After the first release, check once that both packages are public (repository, Packages, Package settings). Otherwise `docker pull` asks for a
sign-in.

## Signing keys

| Secret in GitHub Actions | Signs | Public half |
|---|---|---|
| `MONITORLY_RELEASE_SIGNING_KEY` | `SHA256SUMS` of releases | `apps/agent` and `install-agent.sh` |
| `MONITORLY_PLUGIN_SIGNING_KEY` | Plugins in the marketplace | Default of the trusted plugin keys in the server |

Keep a copy of both private keys offline. Without the release key, installed agents refuse every later update and have to be installed again. If
a key becomes known to others, publish a release with a new public key, signed with the old one, and tell people to update at once.

## Plugins

1. Raise the version in the plugin's `manifest.json` and `Cargo.toml`, with a line in `changelog`.
2. Build and sign: `MONITORLY_PLUGIN_SIGNING_KEY=… scripts/build-plugins.sh`. This also writes `marketplace/index.json`.
3. Upload `target/packages/*.mplug` to the `plugins-v1` release. It must never become the "latest" release, because installers download from
   there.
4. Commit `marketplace/index.json`. The Pages workflow publishes it.

Do not build again between steps 3 and 4: the index contains the checksums of exactly these files.
