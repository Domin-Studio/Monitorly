# Architecture decisions

Short records of choices that would be expensive to change, with the reasons that led to them.

| | Decision |
|---|---|
| [0001](0001-one-process.md) | One process instead of several services |
| [0002](0002-no-redis.md) | No Redis |
| [0003](0003-portable-sql.md) | One set of queries for four databases |
| [0004](0004-webassembly-plugins.md) | Plugins are interpreted WebAssembly |
| [0005](0005-ring.md) | ring as the cryptography provider for TLS |
| [0006](0006-apache-licence.md) | Apache-2.0 as the licence |
| [0007](0007-agents-dial-out.md) | Agents connect to the server and decide what they run |
| [0008](0008-uptime-from-periods.md) | Uptime is calculated from periods |
| [0009](0009-server-rendered-status-pages.md) | Status pages are rendered on the server |
