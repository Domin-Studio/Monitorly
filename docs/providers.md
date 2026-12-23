# Providers

Is it us, or is it the hosting company? Monitorly reads the public status pages of infrastructure providers and shows their
announcements next to your own monitors.

**An announcement never changes the status of a monitor.** Your checks alone decide that. A provider that reports a problem
does not make your service down, and one that reports "all good" does not make it up. Outages during an incident of a
provider still count as downtime.

## Follow a provider

Open **Providers** and choose **Subscribe**. These are included:

OVHcloud, Hetzner, DigitalOcean, Akamai Cloud (Linode), Vultr, Scaleway, AWS, Azure, Google Cloud, Oracle Cloud, IONOS Cloud,
UpCloud, Cloudflare, Akamai, bunny.net, GitHub, Vercel, Netlify, Fly.io, Render, Supabase, MongoDB Atlas, Hostinger, Kinsta,
Gandi and GoDaddy.

[Plugins](plugins.md) can add more, and you can [add your own](#add-a-provider).

Only providers that somebody subscribed to or linked are read, every three minutes by default. The announcements appear in
their own tab.

Large providers publish many announcements. Under **Options**, limit alerts to what concerns you:

| Option | Meaning |
|---|---|
| Send alerts | On by default. Off means that you only see announcements in the dashboard |
| Only about | Words such as a region, data centre or product. Whole words are compared, but `GRA` also finds `GRA11` |

To receive messages, you also need a [notification rule](notifications.md#rules) with the events "Provider reports an
incident", "Provider announces maintenance" or "Provider resolves an incident". Announcements that already exist when you
subscribe do not cause messages.

## Link a monitor

Edit a monitor and add the provider under **Link a provider**. You can narrow it to components and regions. Then:

- the page of the monitor shows announcements that are active or overlap with an outage;
- [analytics](analytics.md) show how much of the downtime fell into incidents of the provider;
- alerts about this provider are sent, unless you turned them off in its options.

**Detect from the address** suggests the provider. It looks at the name, its DNS records and the owner of the IP address. For
the last step, it asks the public registries of IP addresses, which therefore see the address you look up. The result is a
suggestion: behind a service such as Cloudflare, it finds Cloudflare and not the server behind it.

## Add a provider

Under **Providers**, choose **Add custom provider** and one of these sources. An organisation can have 100.

| Source | What to enter |
|---|---|
| Statuspage | The address of a status page that runs on Atlassian Statuspage. Many companies use it. The address of the page is enough |
| RSS or Atom | The address of the feed |
| JSON | An address that returns a list, and which field means what |
| Webhook | Nothing. You get an address to which the provider, or your own script, sends announcements |

**Test feed** shows what Monitorly understood before you save.

Sources must be reachable publicly, unless an instance administrator [named the network](monitors.md#private-addresses). They
cannot need a password, and up to 8 MiB are read.

### Field mapping for JSON

| Field | Example |
|---|---|
| List of announcements | `data.incidents`. Empty if the answer itself is the list |
| Title, Text | `name`, `body` |
| State, Start, End, Last update | `status`, `created_at` |
| Identifier | `id`. Recognises an announcement again when it changes |
| Incident or maintenance, Impact, Components, Regions, Link | Optional |

If the feed has words of its own, tell Monitorly what they mean, for example that `fixed` means resolved.

### Webhook

The address is shown once. Whoever knows it can post announcements, so treat it like a password. Send JSON:

```sh
curl -X POST https://monitor.example.com/api/v1/provider-hooks/mph_… \
  -H 'Content-Type: application/json' \
  -d '{ "id": "2041", "title": "Network maintenance in Berlin", "kind": "maintenance", "state": "scheduled",
        "starts_at": "2026-05-04T22:00:00Z", "ends_at": "2026-05-05T02:00:00Z" }'
```

`kind` is `incident` or `maintenance`, and `state` is `scheduled`, `active` or `resolved`. Send the same `id` again to change
an announcement. Also understood are `impact`, `body`, `url` and `components`.

Webhooks from Atlassian Statuspage are recognised without any field mapping.

## Limits

- Monitorly knows only what a provider publishes. Many report problems late, or not at all.
- Some feeds never say when a problem is over. Such an announcement counts as over after a week without news.
- If a feed cannot be read, the provider is marked "Feed not readable". Your monitors are not affected.
- The adapters depend on the format of each status page. When a provider changes it, the adapter needs an update.
