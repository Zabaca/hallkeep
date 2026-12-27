# 31. What the tickets of stage 4 share

**Outcome:** 32 to 36 can be built side by side, as 10 did for stage 2.

**Owns:** everything, for as long as it takes. Nobody else builds meanwhile.

## Build

- **One migration:** SAML connections and certificates (one for each organization, long-lived, the next one made ready beside it), provisioning connections with their sealed secret, what was provisioned (which record in the app belongs to which membership), previews, offboarding reports, templates an app was made from, an id a person had elsewhere for one app, hashes brought from elsewhere. Walls, policies, rows in the walking tests.
- **Types, events, permissions, traits, one module for each ticket** in `store`, `api` and `console`. Crates `saml` and `scim`, empty and wired. Dependencies through `cargo deny`; for `samael`, read its closed issues, changelog and releases since 2026-12-24 first (ADR 0009) and write down what was found.
- **Outgoing requests** go through one client of ours: only `https`, no private network address unless the operator allows it (checked after the name was looked up and again on a redirect), limits on time and size, nothing secret in a log. 11's logout calls move to it.
- What stage 2 and 3 did in two ways is made one.

## Done when

`scripts/check` passes, and each of 32 to 36 can name the files that are its own.

## What is left of it (2026-12-27)

Nobody waits for it any more. The tables of SAML come with 32b and 32c. The one client for what goes out is there since 11 (`crates/hallkeep/src/outgoing.rs`). What stands alone is built ahead: 32a (merged), 33a, 36a. Left for this ticket: the tables of provisioning and of previews, an id that a person had elsewhere for one app, and the words that `account` gets in the report on leaving. One builder makes them after 27, in one migration, before 33 and 36 go into the program.
