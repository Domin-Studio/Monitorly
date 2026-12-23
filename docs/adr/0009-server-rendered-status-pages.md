# 0009: Status pages are rendered on the server

**Context.** Status pages are read when something is broken, often on a phone with a bad connection, by many people at once. The editor should
show exactly what will be published.

**Decision.** A page is a JSON document of sections, columns and blocks. One Rust function turns it into complete HTML with its styles
inside. The editor's canvas shows the output of the same function. Published pages work without JavaScript. One small script of
Monitorly's own adds comfort: tooltips, arrow keys on the uptime bars and times in the visitor's time zone.

**Consequences.**
- The first response is the whole page. It works with scripts blocked and can be cached.
- What the editor shows is what visitors get, because there is only one implementation.
- The content security policy allows this one script by its nonce and nothing else, so a mistake in the handling of user content has far
  less effect.
- An open page updates by loading again every two minutes, not live.
- Every change in the editor needs a request for a new preview.
