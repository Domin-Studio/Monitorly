# Status pages

A status page tells your users what works and what does not. You design it in the dashboard, and visitors need no account.

## Create one

1. Open **Status pages** and create a page. Choose a name, a short address, a template and the monitors to show.
2. Change it in the editor.
3. Press **Publish**. Until then, nobody else sees anything.

The page is at `https://monitor.example.com/status/<short address>`. The short address has 2 to 60 lowercase letters, digits
and hyphens.

| Template | Contents |
|---|---|
| Classic | Banner, monitors with 90-day bars, past incidents |
| Minimal | Only the essentials |
| Detailed | With charts and figures |

A template is only a starting point. Everything can be changed.

## The editor

Click an element to change it, and drag it to move it. A page consists of sections with up to four columns, which contain
blocks.

| Panel | For |
|---|---|
| Add | New sections and blocks |
| Layers | The structure as a list. The easiest way to select something small |
| Theme | Colours, fonts, spacing, and [your own themes](themes.md) |
| Page | Title, description, icons, language, time zone, custom CSS |
| Versions | Everything ever published |

At the top you switch between computer, tablet and phone. Sizes and visibility can differ for each. Press `?` for all
keyboard shortcuts; everything can be done without a mouse.

**Changes are saved as a draft** while you work. Visitors see them after **Publish**. Before that, a list shows what changed
and warns about problems, such as pictures without a description or text that is hard to read. If a colleague changed the
draft in the meantime, you are told instead of overwriting it.

**Versions.** Each publication is kept. Restoring one copies it into the draft, so you can look at it before you publish it.

**Unpublish** takes the page offline. The design and the subscribers remain.

### Blocks

| Group | Blocks |
|---|---|
| Status | Overall status, monitor list, service groups, uptime figures, response time chart, active incidents, incident history, maintenance, provider announcements |
| Content | Heading, text, image, button |
| Layout | Header, separator, footer |
| Contact | Contact details, social links, subscribe form |
| Plugin | Components from [plugins](plugins.md) |

Visitors see only what you add. Give monitors a public name if the internal one says too much. Error messages and addresses
of your monitors never appear by themselves.

The figures are at most about 15 seconds old. Days are divided in the time zone of the page, which is UTC unless you change
it.

### Language

The language setting translates the built-in words, such as "All systems operational" and dates. English, German, French,
Spanish, Polish, Dutch, Portuguese and Italian are available. Your own texts stay as you wrote them.

### Pictures

PNG, JPEG, WebP, GIF and SVG, up to 2 MiB each and 200 MiB for each organisation. Everybody who knows the address of a
picture can open it, even if the page is protected. A picture on a published page cannot be deleted.

### Custom CSS

Under **Page**, you can add up to 64 KB of CSS. It applies only to the page itself. The editor lists what it had to remove:

- `@import`, `@font-face` and addresses of other servers, because they would tell those servers who visits your page.
  Uploaded pictures (`/assets/…`) are fine;
- `position: fixed`, nested rules, `attr()` and `image-set()`;
- all at-rules except `@media`, `@supports`, `@container` and `@keyframes`.

HTML and scripts cannot be added. Pages load nothing from other servers.

## Who can see it

| Access | Meaning |
|---|---|
| Public | Everybody. You decide whether search engines may list it |
| Password | Everybody with the password, at least 6 characters. It is asked again after 7 days. A new password ends all existing access |
| Private | Only signed-in members of the organisation |

Do not combine private access with your own domain: the sign-in of the dashboard does not apply there.

## Your own domain

A page can appear at an address such as `status.example.com`.

1. Enter the domain in the settings of the page. Monitorly shows two DNS records.
2. Create them with your DNS provider: a `CNAME` that points to your Monitorly server, and a `TXT` record at
   `_monitorly.status.example.com` that proves that the domain is yours.
3. Press **Verify domain**. New DNS records can take some time to be visible.
4. Take care of the certificate, see below.

On this domain, only the status page can be opened. The dashboard and the API stay on your main address.

**The domain is checked once.** Monitorly does not look again later. If you give a domain up, remove it from the page as
well.

### Certificate

| Your setup | What to do |
|---|---|
| [Caddy](installation.md#caddy) as described there | Nothing. Caddy obtains a certificate when the first visitor comes. It asks Monitorly first, so only verified domains get one |
| Another reverse proxy | Obtain a certificate for the domain, and pass its requests on to Monitorly with the original `Host` header |
| HTTPS by Monitorly itself | It has a single certificate, which must contain the domain as well |

## Subscribers

With the block **Subscribe form**, visitors leave their email address. This needs a
[mail server](configuration.md#for-the-whole-server). They must confirm it through a link, and every message contains one to
unsubscribe. Addresses that were not confirmed are deleted after 7 days.

Subscribers get a message:

- for incidents and maintenance, if you tick that option when you write them;
- when Monitorly opens or resolves an [incident automatically](incidents-and-maintenance.md#automatic-incidents) for a
  monitor on the page.

Editors can see the addresses and remove them.

## On other websites

A status page cannot be shown inside a frame on another website. Use one of these instead. They exist for each page, below
its address:

| Address | Contents |
|---|---|
| `/status/<page>/summary.json` | Current state as JSON. Scripts on other websites can read it if the page is public |
| `/status/<page>/feed.atom` | Incidents and maintenance as a feed |
| `/status/<page>/badge.svg` | A small picture with the current state |

```html
<a href="https://monitor.example.com/status/acme">
  <img src="https://monitor.example.com/status/acme/badge.svg" alt="Current status">
</a>
```

For a single monitor on the page, add `?monitor=mon_…`. `&label=Website` changes the text on the left.

## Keep it reachable

If the status page runs on the same server as your service, both fail together. Run Monitorly elsewhere.
