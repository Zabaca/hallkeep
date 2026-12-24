# 3. The server is one Rust program over Postgres, its only store

Status: accepted, 2026-12-23

## Context

The owner's complaint about authentik, after long use, is what it costs to run. Its setup guide asks for 2 CPU cores and 2 GB of memory, as does Zitadel's Compose guide. Rauthy, in Rust with an embedded database, says about 40 MB. The owner is content to need Postgres and already runs one.

## Decision

The server is one Rust program that serves the sign-in pages, the console, the API and the background work. Everything it must remember is in Postgres. There is no second database, no cache server and no separate worker.

## Consequences

- Someone setting it up needs a Postgres, which is the hardest step of a ten minute setup, so the setup has to help with it.
- When the database is unreachable nobody signs in. What an operator needs to repair the database must not itself depend on Hallkeep.
- Several copies of the program can run over one database, so nothing that matters is kept only in a program's memory.
- A database that sleeps when idle makes the first sign-in after a quiet spell slow.
- Backups are the database's own, and whoever runs it sees to them.

## Alternatives considered

- **An embedded database**, alone or as a choice beside Postgres: an easier first setup, against two stores to write and test for in a program where a difference between them is a security bug. Worth reopening if needing Postgres turns people away.
