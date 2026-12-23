# 0004: Plugins are interpreted WebAssembly

**Context.** Plugins should add checks, channels, feeds, widgets and more, be installable from a public list, and not endanger the server
that runs them. Dynamic libraries have full access to the process. Separate programs are hard to restrict in the same way on Linux and
Windows. Embedded scripting languages tie authors to one language and are difficult to limit.

**Decision.** A plugin is a WebAssembly module with a manifest. It runs in the `wasmi` interpreter and reaches the outside only through a
few host functions, each of which checks the permissions the administrator granted. Every call gets a new instance with limits on
memory, computation and time.

**Consequences.**
- A plugin cannot read files, open sockets or see secrets it was not given, whatever its code does.
- Interpreting is slower than compiling. Plugins mostly wait for HTTP answers, so this does not matter in practice. In return no code is
  generated at run time, which keeps the attack surface small and works on every platform.
- Plugins cannot keep connections open between calls. Protocols that need this belong into a check of the core.
- Authors can use any language that compiles to WebAssembly. The kit is for Rust.
