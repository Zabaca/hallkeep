# 1. One core serves company login and app login, and company login ships first

Status: accepted, 2026-12-23

## Context

The owner wants an open source alternative to Okta that is lighter and better to use than authentik, and also wants what Zitadel offers developers: sign-in for the apps they build. The large vendor in this field sells these as two products. They share people, sessions, passkeys and OIDC, and differ in nearly everything around them: who adds the people, who chooses the product, and what wins them over.

## Decision

Both are built on one core, in one program. Company login is built and released first, and app login follows once one of the owner's own apps has run on it.

## Consequences

- What app login needs from the core is designed in from the start, because it is painful to add later: organizations (ADR 0002), a complete public API (ADR 0005), and a look set per organization or app rather than per installation.
- What only app login needs waits: open sign-up, protection from fake sign-ups, libraries for developers.
- Where the two meet is a reason to choose it: an app's business customer brings its own company login, over SAML or OIDC, with nothing extra to buy.

## Alternatives considered

- **Company login alone.** Simpler, but organizations would then be fitted to a finished core.
- **Both at once.** Two audiences and two sets of screens before either has been used by anyone.
- **Building on an existing Rust server.** Rauthy has no SAML in its feature list; Kanidm's maintainers argue against adding it; FerrisKey has a basic form of it. The interface and the shape of the core are what this product is for, so it owns both.
