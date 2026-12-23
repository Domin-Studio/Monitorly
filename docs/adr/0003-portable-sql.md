# 0003: One set of queries for four databases

**Context.** SQLite is right for most installations and needs no setup. Others already run PostgreSQL, MySQL or MariaDB and want to use
it. Separate queries for each database tend to drift apart, and the rarely used ones break unnoticed.

**Decision.** Queries are written once in a common subset of SQL. The few real differences, such as upserts, are methods of
`Dialect` in `crates/db`. Migrations are one file with placeholders for type names. The complete integration tests run against all four
databases in CI.

**Consequences.**
- No feature works on one database only.
- Special features such as `JSONB` indexes and partitions are not used. Summaries per hour and day keep the queries fast without them.
- Backups are logical, so they also move an installation from one database to another.
- MongoDB and other document databases are not supported. They would need a second implementation of everything.
