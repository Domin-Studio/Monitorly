# Fediverse server

Checks servers that publish [NodeInfo](https://nodeinfo.diaspora.software/): Mastodon, Pixelfed, PeerTube, Lemmy, Misskey, GoToSocial and most others.

A check asks for `/.well-known/nodeinfo` and the document it points to. Unlike a plain HTTP check, this proves that the application itself answers, not just its web server. The result includes software, version, user counts and whether registrations are open.

| Result | When |
|---|---|
| Up | NodeInfo is valid and meets your expectations |
| Degraded | It took longer than "Slow after" |
| Down | No answer, an error status, invalid NodeInfo, unexpected software, or closed registrations when they must be open |

## Permissions

- **Connect to any website**: you choose the server.
- **Reach your private network**: only needed for a server with a private address.
