# Notifications

Two things are needed before anybody is alerted:

- a **channel** says where a message goes, for example to a Discord channel;
- a **rule** says which events go to which channels, and when.

A channel alone sends nothing.

## Set up

1. Open **Notifications**, **Channels**, and create one. Press the test button: a message should arrive.
2. Open **Rules** and create one. The suggested events are a good start. Choose the channel in the first step.
3. Look at **Deliveries** when something does not arrive. It lists every message with its result.

Editors, administrators and owners can do this.

## Channels

Tokens, passwords and webhook addresses are encrypted and never shown again. When you change where a channel sends to, for
example its address, you must enter them again. This way nobody can redirect a stored token to a server of their own.

### Email

Enter up to 20 addresses. The mail server is set for the whole instance under
[Settings, Instance, Email](configuration.md#for-the-whole-server). Without it, email channels fail.

### Discord

1. In Discord, open **Edit Channel**, **Integrations**, **Webhooks**, and create a webhook.
2. Copy its URL into Monitorly.

To mention somebody, enter `@here`, `@everyone`, the ID of a role, or `user:` followed by the ID of a user. You see IDs in
Discord after turning on developer mode. A thread ID sends to a thread.

### Slack

1. Create an app at [api.slack.com/apps](https://api.slack.com/apps) for your workspace.
2. Turn on **Incoming Webhooks**, choose **Add New Webhook** and pick the channel.
3. Copy the webhook URL.

Mentions are `here`, `channel`, a member ID (`U…`) or a user group ID (`S…`).

### Microsoft Teams

1. In Teams, open **Workflows** for the channel.
2. Choose the template that posts to a channel when a webhook request is received.
3. Copy the URL at the end.

### Telegram

1. Write to **@BotFather**, send `/newbot` and copy the token. It looks like `123456789:ABC…`.
2. Add the bot to the group or channel, or write to it first in a private chat.
3. Enter the chat: the name of a public channel, such as `@mychannel`, or a number. You find the number by opening
   `https://api.telegram.org/bot<token>/getUpdates` after somebody has written in the chat. For groups it is negative.

A topic ID sends to a topic of a group. "Silent" delivers without a sound.

### Mattermost

Open **Integrations**, **Incoming Webhooks**, add one and copy its URL. If you do not see the menu, an administrator has to
allow it. Channel and user name can be changed if your server permits that.

### ntfy

Choose a topic and subscribe to it in the app. On the public server `ntfy.sh`, everybody who knows the topic can read the
messages, so use a long random name, or a server of your own with an access token.

### Gotify

In Gotify, open **Apps**, **Create application**, and copy the token. Enter it with the address of your server.

### Pushover

You need two values: the **user key** from the start page of your account, and the **API token** of an application you create
there. A device name limits the messages to one device.

### PagerDuty

In a service, add the integration **Events API v2** and copy its integration key. Choose the region of your account, US or
EU. When a monitor recovers, the alert in PagerDuty is resolved. The test alert resolves itself too.

### Webhook

Sends each message as JSON to an address of yours, for your own programs. With a signing secret, you can verify that it comes
from Monitorly:

| Header | Content |
|---|---|
| `X-Monitorly-Event` | Name of the event, for example `monitor.down` |
| `X-Monitorly-Event-Id` | Its ID. A repeated delivery has the same one |
| `X-Monitorly-Timestamp` | Time of sending |
| `X-Monitorly-Signature` | `v1=` and the HMAC-SHA256 of the timestamp, a dot and the body, in hexadecimal |

Compute the signature over the body exactly as received, compare it in constant time, and reject old timestamps. Answer with
a 2xx status. Everything else is tried again.

### HTTP request

For services that expect their own format. You choose the method, address, headers and body. Placeholders are replaced:

```json
{ "text": "{{event.title}}", "details": "{{event.message}}", "monitor": "{{event.monitor.name}}" }
```

### From plugins

[Plugins](plugins.md) add more, for example Matrix.

### Services in your own network

Channels can send only to public addresses. For a Gotify or Mattermost server in a private network, the same two permissions
as for [monitors](monitors.md#private-addresses) are needed: an instance administrator allows private addresses in general or
names the network. In the first case, an administrator of the organisation also allows it for the channel.

## Rules

### What to report

New rules begin with the events below that are marked with a tick.

| Event | Suggested | Severity |
|---|---|---|
| Monitor goes down | ✓ | critical |
| Monitor recovers | ✓ | information |
| Monitor is degraded | | warning |
| Heartbeat is missed, Job reports a failure | ✓ | critical |
| Certificate expires soon, Domain expires soon | ✓ | warning |
| Agent goes offline | ✓ | critical |
| Agent comes online | | information |
| Incident is opened | | warning |
| Incident is updated, Incident is resolved | | information |
| Maintenance is scheduled, starts, ends | | information |
| Provider reports an incident | | warning |
| Provider announces maintenance, resolves an incident | | information |

**Lowest severity** filters further. Recoveries always pass, so nobody is left waiting for the end.

**Applies to** limits a rule to single monitors, groups or tags. Such a rule does not report events without a monitor, for
example an agent that goes offline. Use a rule for everything for those.

### Whom to tell, and when

A rule has up to 10 steps. Each has a delay and one or more channels. This is how you escalate:

| Step | After | Channel |
|---|---|---|
| 1 | 0 minutes | Team chat |
| 2 | 15 minutes | Email to the person on call |
| 3 | 1 hour | PagerDuty |

Later steps are cancelled when the monitor recovers or somebody **acknowledges** the incident. Acknowledging needs an
incident, which Monitorly [opens automatically](incidents-and-maintenance.md#automatic-incidents) by default.

| Option | Meaning |
|---|---|
| Remind every | Repeats the last step until it is over. At least 1 minute |
| Collect events for | Waits up to an hour and sends one message for everything that happened. Useful when many monitors depend on each other |
| Quiet hours | Messages in this time wait until it ends. "Send critical events anyway" makes an exception |
| Tell the same people when it is over | On by default. Only channels that got the alert get the recovery |

### When no alert is sent

- The monitor is paused or in [maintenance](incidents-and-maintenance.md#maintenance).
- A monitor it [depends on](monitors.md#dependencies) is down.
- It failed in some locations only, so it is degraded. Add the event "Monitor is degraded" if you want to know.
- It failed fewer times in a row than you required.

## Delivery

Messages are stored before they are sent, so a restart does not lose them. If a service does not accept one, Monitorly tries
up to 8 times in about an hour, with growing pauses. It waits longer if the service asks for it.

After that, the message is **failed**. The page **Deliveries** shows the reason, and **Retry** sends it again. If the outage
ends while the alert could not be delivered, the outdated alert is dropped.

When more than four alerts wait for the same channel, they are combined into one message, so a large outage does not flood
it.

A message can arrive twice in rare cases, for example if the connection breaks after the service accepted it. It is never
silently lost.

Alerts leave through the network of the server. If that fails, no message can go out. Watch Monitorly itself
[from outside](configuration.md#health-and-metrics).
