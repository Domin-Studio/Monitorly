# 0007: Agents connect to the server and decide what they run

**Context.** Agents run in private networks and on hosts that must not be reachable from outside. They follow instructions from a server
that may one day be compromised.

**Decision.** The agent opens one WebSocket to the server and keeps it open. What the agent is willing to do is set in a file on its own
host: kinds of checks, networks, containers and scripts. The server can ask for a script by name but cannot send one.

**Consequences.**
- No port has to be opened at the agent's side.
- Someone who takes over the server can make agents run checks within these limits, but cannot run commands on their hosts.
- Allowing a new script needs access to the agent's host. This is inconvenient on purpose.
- The server schedules all checks. An agent without a connection does not check anything, and the monitor treats it as "no answer".
