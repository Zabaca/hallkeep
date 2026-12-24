# 5. The console has no private door: what it does, the public API does

Status: accepted, 2026-12-23

## Context

App login is chosen by developers, who will build on the API. Company login is increasingly run by scripts and by AI agents as well as by a person at a screen. An API added beside a finished console is always missing whatever the console did for itself.

## Decision

The console is a client of the same documented API anyone else can use, with the same permission checks. Nothing in it reaches the database or an unlisted endpoint.

## Consequences

- A feature is designed as an API before it is a screen, and is not finished until both are.
- Permissions are checked in one place, for a person and a script alike.
- The API is a promise from the first release: changing it breaks other people's programs.
- The sign-in pages are not part of the console. They handle passwords and codes and stay as small as they can be.

## Alternatives considered

- **Pages rendered from the database**, with an API for a chosen part: quicker to a first screen, and the reason such APIs are incomplete.
