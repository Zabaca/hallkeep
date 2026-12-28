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

Nothing. What it was to make came with others: the tables of SAML with 32b and 32c, those of provisioning and previews with 33b (0045), the one client for what goes out with 11 (`crates/hallkeep/src/outgoing.rs`), the report on leaving with 34. Which template an app was made from is not kept, since nothing asks for it. The rest is migration 0046.

### 31-rest, built (0046)

| | |
|---|---|
| `known_elsewhere` | Who a member was at the server that they came from: the id and the name there, each once in the organization and never given to anybody else, also after they left. Whether the move made them, and when they first signed in here |
| `app_person_ids` | What an app called somebody before it came here. `app_calls` reads it for all that an app is told: tokens, userinfo, front check, a told sign-out, the test sign-in. SAML has its own table |
| `moves` | What would come, with its print, for a day. An owner says yes to it in person |
| `passwords.unused_until` | When a brought password that nobody used opens nothing any more. The first right use takes it away |
| `store::moving` | `ask_for_move`, `move_shown`, `agree_to_move`, `who_came`, `bring`, `keep_app_person_ids`. All but the owner's two are for the machine itself |
| `account` in the report on leaving | Six words. All but `by_hand` wait for 33f |

**Decided here**

- *A yes ends with what it is for,* a day after the look, and a yes makes that no longer: no end in the store ever moves later.
- *An address signs them in by the owner's word, and no app is told it* until they say themselves that it is theirs (R43).
- *A member is found by an address only once they said here that it is theirs.* Otherwise the log would tell the organization that somebody has shown an address that an admin wrote. Whoever runs the command is told to ask them.
- *Whoever left is not brought back,* and whoever belongs to another organization alone is not taken in.
- *A second run brings the password that they have there by then,* or takes the first one away, for as long as they never signed in here. After that nothing of theirs is touched.
- *An app's ids are kept for all who are named or for nobody,* before anybody of them opened it here, and not for an app that is open to another organization or that uses SAML.
- *The letter of seven days* is for whoever the move made, who never signed in and has no role inside Hallkeep, when an admin starts it. When it is used that is asked again, and else it counts for an hour from when it was made.
