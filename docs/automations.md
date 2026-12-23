# Automations

An automation does something when something happens: restart a service when its monitor goes down, pause monitors during a
deployment, or open an incident when another system calls.

Find them under **Settings**, **Automations**. Editors, administrators and owners can create them.

An automation has a **trigger**, optional **conditions** and up to 20 **steps**.

## Triggers

| Trigger | Runs |
|---|---|
| On an event | when one of the chosen events happens. They are the same as for [notifications](notifications.md#what-to-report) |
| At fixed times | by a cron expression with five fields, in a time zone you choose. `0 6 * * 1-5` means 6:00 from Monday to Friday. Times that pass while the server is off are not made up for |
| When called | when something sends a `POST` to its address |

### When called

The address is shown once, after saving. Whoever knows it can start the automation, so treat it like a password. **Create new
address** replaces it, and the old one stops working at once.

```sh
curl -X POST https://monitor.example.com/api/v1/hooks/mah_… \
  -H 'Content-Type: application/json' -d '{"service":"shop","version":"4.2"}'
```

The answer is 202 as soon as the call is accepted. This does not mean that the conditions held or the steps worked; the list
of runs shows that. An automation accepts 30 calls a minute.

## Conditions

All conditions must hold. They compare a field of the event, such as the title, the severity, the name, the target, the type
or the tags of the monitor, or a value from the call (`data.service`). For tags, "contains" compares whole tags.

Automations at fixed times have no conditions.

**Wait at least** sets a pause before the automation can run again for the same monitor. Use it when a step such as a restart
needs time to work. The pause is forgotten when the server restarts.

## Steps

They run in order. If one fails, the others still run, and the run is marked as failed. Each may take up to 60 seconds.

| Step | Notes |
|---|---|
| Send an HTTP request | Up to 20 seconds. Redirects are not followed, and every status except 2xx is a failure |
| Send a message to a channel | Uses a [notification channel](notifications.md#channels) |
| Open an incident | Not shown on status pages. While it is open, no second one is opened for the same monitor |
| Resolve the incident | All open incidents of the monitor |
| Pause monitors, Resume monitors | |
| Check monitors now | |
| Start maintenance | From now on, for at least a minute. Not shown on status pages |
| Run a plugin step | From a [plugin](plugins.md), for example create an issue on GitHub |

Placeholders put values of the event into texts and requests:

| Placeholder | Value |
|---|---|
| `{{event.title}}`, `{{event.message}}` | What happened |
| `{{event.monitor.name}}`, `{{event.monitor.target}}` | The monitor |
| `{{event.data.service}}` | A value from the call |
| `{{secret:NAME}}` | A secret from the [vault](accounts-and-permissions.md#the-vault). Only in HTTP requests |

Credentials in headers must come from the vault. HTTP requests reach only public addresses. For private ones, an
administrator must allow it in the step, and an instance administrator [in general](monitors.md#private-addresses).

## Example: restart a service

A small service on your machine accepts a request and restarts the shop.

| Part | Value |
|---|---|
| Trigger | On an event: Monitor goes down |
| Condition | Monitor name equals `Shop` |
| Wait at least | 10 minutes |
| Step 1 | HTTP request: `POST https://ops.example.com/restart/shop`, header `Authorization: Bearer {{secret:ops_token}}` |
| Step 2 | Message to the team chat: `Restarted the shop because it was down: {{event.message}}` |

## Try it and look at runs

**Run now** starts an automation without its trigger and without checking conditions. The steps really happen. There is no
monitor in this case, so placeholders about it stay empty. The list of runs shows the result of each step and is kept for 90
days.

Incidents that an automation opens and maintenance that it starts do not start other automations, so these cannot run in
circles.
