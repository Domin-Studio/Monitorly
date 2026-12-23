# Plugins

Plugins add things Monitorly does not have built in: monitor types, notification channels, provider feeds, dashboard widgets,
status page components, sign-in methods and automation steps. This page is for people who run Monitorly. To write a plugin,
see [plugin development](plugin-development.md).

## Install

Only instance administrators can install, change or remove plugins. A plugin is installed once and is then available to every
organisation on the instance.

1. Open **Plugins**. Choose a plugin from the marketplace, or upload a `.mplug` file.
2. Read the permissions. Sensitive ones are marked.
3. Confirm. The plugin starts immediately; no restart is needed.

If the plugin has settings, fill them in next. Passwords and tokens are encrypted before they are stored and are never shown
again.

| Plugin adds | Where to find it |
|---|---|
| Monitor type | Monitors, New monitor |
| Notification channel | Notifications, New channel |
| Provider feed | Providers |
| Dashboard widget | Overview |
| Status page component | Status page editor, Plugin block |
| Sign-in method | Sign-in page |
| Automation step | Settings, Automations, Add step |
| Data source | Page of the plugin, Data. Shows current values, nothing is stored |

A `.mplug` file can have up to 16 MiB. If you wait longer than 15 minutes before confirming, choose it again.

Settings of a plugin apply to every organisation, so everybody on the instance shares, for example, its access token.

### Available plugins

| Plugin | Adds |
|---|---|
| Error budget | A dashboard widget, a status page component and an automation step for service level targets |
| Fediverse server | Monitor for Mastodon and similar servers |
| GitHub Actions | Monitor for workflow runs |
| GitHub Issues | Automation steps for issues |
| HTTP sign-in | Sign-in that asks a web service of yours |
| Matrix | Notification channel |
| Slack status | Provider feed |

### Update

When the marketplace has a newer version that fits your Monitorly, it shows **Update**. For a plugin from a file, upload the
new file. Settings and data are kept. An older version than the installed one is refused; remove the plugin first if you
really want to go back.

## Permissions

A plugin can do nothing outside its own computation unless you allow it. Monitorly checks every request against what you
granted, not against what the plugin claims.

| Permission | What it allows |
|---|---|
| Connect to *host* | HTTP requests to that host only. `*.example.com` covers subdomains but not `example.com` itself |
| Connect to any website | HTTP requests to every public host. Needed when you enter the address yourself |
| Reach your private network | Extends the two above to private and loopback addresses. Cloud metadata services stay blocked |
| Read the secret *name* | One named password from the plugin's settings |
| Check sign-in credentials | Receives usernames and passwords of people who choose this sign-in method |
| Receive events | Every status change, incident and maintenance of every organisation, with monitor names and targets |
| Store data | Up to 1,000 entries of its own, 256 KiB each |

You can refuse single permissions. The plugin keeps running, and whatever needs the permission fails with a message that
names it. "Connect to any website" together with a permission to see data means the plugin could send that data anywhere:
grant this combination only to plugins you trust.

You can withdraw a permission later on the page of the plugin.

An update that asks for more shows the new permissions before it is installed.

## Trust

| Label | Meaning |
|---|---|
| Verified | Signed with a key listed under trusted plugin keys in the instance settings |
| Signed | Unchanged since its author signed it, but the key is not on your list |
| Unsigned | Nothing proves who made it, or that it was not changed |

A package whose signature does not match is always refused. The signature covers the manifest and the program. It does not
cover the icon and the README.

A signature says who made a plugin, not that it is good. Permissions apply in full to verified plugins as well.

## Isolation

Plugins are WebAssembly programs that run in an interpreter inside the server. They have no access to files, environment
variables, processes, the database or other plugins. Every call starts from a clean state and is limited:

| Limit | Value |
|---|---|
| Memory | 32 MiB |
| Computation | about one billion instructions |
| Time | depends on the task, 5 to 30 seconds; a check has the timeout of its monitor |
| HTTP requests | 25, with at most 2 MiB per response |
| Calls at the same time | 4 for each plugin, 16 in total |

A plugin that crashes or hangs fails only the task it was doing. After ten such faults in a row Monitorly disables it and
records the reason.

## Problems

**A check reports "Plugin check failed".** The text after the colon is the reason. If a permission has not been granted, it
is named there.

**The plugin was disabled automatically.** Open its log. It contains the plugin's own messages and every fault of the last 14
days. Update the plugin or fix its settings, then enable it again.

**"It needs Monitorly …" or "It uses plugin API …".** The package was made for a different version. Update Monitorly or
install another version of the plugin.

**A request is refused with "restricted address".** The target is in a private network. Grant "Reach your private network".

**A request is answered with status 301 or 302.** Plugins do not follow redirects by themselves. Enter the final address.

## Remove

Removing a plugin deletes its settings and stored data. Monitors, channels and automations that use it remain and fail until
you change them, so replace those first.

## Another marketplace

The catalogue is a JSON file. To use your own, change the marketplace URL in the instance settings. The format is described
in [marketplace/README.md](../marketplace/README.md). Installing from a file works without any marketplace, also offline.
