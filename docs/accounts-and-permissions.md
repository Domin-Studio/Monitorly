# Accounts and permissions

## Organisations and roles

Everything in Monitorly belongs to an **organisation**: monitors, status pages, secrets and so on. A person can be a member
of several, with a different role in each, and switches between them at the top of the menu.

| | Viewer | Editor | Administrator | Owner |
|---|---|---|---|---|
| See monitors, incidents, status pages, agents, analytics, notifications, automations | ✓ | ✓ | ✓ | ✓ |
| Create and change monitors, heartbeats, incidents, maintenance, status pages | | ✓ | ✓ | ✓ |
| Create and change channels, rules, automations, provider subscriptions | | ✓ | ✓ | ✓ |
| Use secrets in monitors and automations | | ✓ | ✓ | ✓ |
| Add and remove agents | | | ✓ | ✓ |
| See, create and change secrets in the vault | | | ✓ | ✓ |
| Invite and remove members, change roles | | | ✓ | ✓ |
| Allow private addresses for a monitor, channel or automation | | | ✓ | ✓ |
| Change settings and retention, read the audit log | | | ✓ | ✓ |
| Appoint and remove owners, delete the organisation | | | | ✓ |

Nobody can give or take a role above their own. The last owner cannot leave or be removed.

**Give the role of editor only to people you trust with your credentials.** Editors cannot read a secret, but they can use
it. An editor could create a monitor or automation that sends it to a server of their own. Monitorly cannot tell this apart
from normal use. The [audit log](#audit-log) shows who changed what.

**Instance administrators** are separate from these roles. They manage the server: its settings, all users and plugins. The
person who did the setup is the first. This right does not make them a member of other organisations.

## Add people

Under **Settings**, **Members**, invite somebody with their email address and a role. Monitorly sends an email if a mail
server is set up. In any case it shows the link, which you can pass on yourself.

The invitation is valid for 7 days and only for this email address. A new one for the same person replaces the old.

Whether people can create an account without an invitation is a
[setting of the instance](configuration.md#for-the-whole-server). Those who do get an organisation of their own and see
nothing of yours.

If somebody leaves the team, remove them under **Members**. An instance administrator can also disable the account. Then
change the credentials they could use.

## Sign-in

Passwords need at least 10 characters. Common ones, and ones made from the email address, are refused. A session ends after
30 days without use.

**Too many wrong passwords.** After 10 failed attempts within 15 minutes, the account is locked for the address they came
from. Others can still sign in to it from elsewhere. Only after 200 failures in an hour, from anywhere, is the account locked
for all addresses.

### Two-factor sign-in

Turn it on under **Settings**, **Security** with an authenticator app. You get recovery codes, each of which works once. Keep
them somewhere else than your phone: they are shown only this time.

After 10 wrong codes, the sign-in pauses for 5 minutes, and longer each time.

### Forgotten password

"Forgot password" sends a link that is valid for an hour. Without a mail server, or if the phone and the recovery codes are
lost, somebody with access to the server helps:

```sh
monitorly-server reset-password anna@example.com --disable-totp
```

See [commands of the server](configuration.md#commands-of-the-server) for the exact form on your system.

### Sessions

**Security** lists where you are signed in and lets you end each session. Changing your password ends all others.

### Sign-in through plugins

A [plugin](plugins.md) can check credentials against another system. Accounts created this way have no password in Monitorly,
so two-factor sign-in and revealing secrets are not available to them. If an account with the same email address already
exists, the plugin cannot take it over.

## API tokens

Programs use tokens instead of a password. Create them under **Settings**, **API tokens**. A token belongs to one
organisation, has only the permissions you select and is shown once. It can never do more than your own role allows. Choose
the shortest lifetime that works: 30 days, 90 days, a year or unlimited.

Members see their own tokens, administrators see all. A new password ends all sessions but leaves
API tokens valid, so that scripts keep working. If somebody else may have had access to the account, revoke its tokens too. The [API guide](api.md) explains how to use them.

Agents and heartbeats have tokens of their own, which can do nothing else.

## The vault

The vault under **Settings**, **Secrets** stores passwords, tokens and keys for monitors and automations. They are encrypted
with the [master key](databases-and-backups.md#the-master-key).

Use a secret as `{{secret:NAME}}`, or press the key button next to a field. Names can contain letters, digits, `_`, `-` and
`.`. When you change the value, everything that uses it gets the new one.

You do not have to do this yourself for monitors: credentials you type into one are moved to the vault when you save. They
are listed separately as `monitor.…` and are deleted with the monitor.

- **After saving, values are not shown.** Administrators can reveal one after entering their password. This is recorded in
  the audit log and is not possible with an API token.
- **Values are removed from messages.** If a server repeats a password in its error message, Monitorly hides it.
- **A secret in use cannot be deleted or renamed.** Monitorly tells you where it is used.

### Secrets from the environment

If a value must not be in the database, start the server with a variable whose name begins with `MONITORLY_SECRET_`:

```sh
MONITORLY_SECRET_SHOP_DB=postgres://monitor:password@db.example.com/shop
```

Then create a secret with the source "Environment variable" and this name. Only instance administrators can do that. After a
change of the variable, restart the server.

## Audit log

**Settings**, **Audit log** shows administrators who changed what and when, with the address of the client. Sign-ins, exports
and revealed secrets are included. Entries are kept for two years.

Behind a reverse proxy, the addresses are right only if the proxy is [trusted](installation.md#trusted-proxies).
