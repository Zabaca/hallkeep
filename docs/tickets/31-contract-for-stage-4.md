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
| `app_person_ids` | What an app called somebody before it came here. `app_calls` reads it for all that an app is told: tokens, userinfo, front check, a told sign-out, the test sign-in, and SAML where it names people by their permanent id |
| `moves` | What would come, with its print, for a day. An owner says yes to it in person |
| `passwords.unused_until` | When a brought password that nobody used is ended by upkeep, which comes every ten minutes. The first right use takes the day away, and so does whatever sets another password, also by an older copy |
| `store::moving` | `ask_for_move`, `move_shown`, `agree_to_move`, `who_came`, `bring`, `look_at_app_person_ids`, `keep_app_person_ids`. All but the owner's two are for the machine itself |
| `account` in the report on leaving | Six words. All but `by_hand` wait for 33f |

**Decided here**

- *A yes ends with what it is for,* a day after the look, and a yes makes that no longer: no end in the store ever moves later.
- *An address signs them in by the owner's word, and no app is told it* until they say themselves that it is theirs (R43).
- *A member is found by the address that the organization shows for them,* and is taken for the one who comes only once they said here that it is theirs and have shown it. Otherwise the answer is that they have to say so, whether anybody has shown the address or not, and nobody new comes. The organization is asked first and nothing else before it, or an admin could write a guess and read from the answer whether it is right. Whoever runs the command is told to ask them.
- *Whoever left is not brought back,* nor is anybody with the address that the organization has of somebody who left: a person decides who that is, with an invitation. An address that belongs to somebody whom this organization does not show with it is not taken either.
- *A second run brings the password and the second step that they have there by then,* or takes away what is there no more, for as long as they never signed in here. Each time anew, since what is sealed cannot be compared, and each time with an entry in the log. After that nothing of theirs is touched.
- *An app's ids are kept for all who are named or for nobody,* before anybody of them opened it here, and not for an app that is open to another organization or that uses SAML. It takes an owner's yes as bringing people does, and the print is of these ids too, which the page shows (36d). For an app that comes after the day of the first yes there is another look and another yes. No file, agent or admin's change writes one.
- *One id at one app is one person's for good,* also after they left or were removed. It is never one that we made for somebody else in the organization: the database refuses it when it is brought and when we make one. Capitals make no difference: OpenID Connect tells them apart, and not every app does. Where two people had ids there that differ in nothing else, none is kept for that app until one of them is changed. An app that is removed and added again is a new app here, and its ids stay with the first. They go 30 days after it, when all that ended with it was told.
- *What an app sees that had authentik's id and is asked by another protocol later:* the same id for the same person, with OpenID Connect, a front check, and SAML with a permanent id. With SAML by address it is told the address, and with an id that an admin gave them there, that one. Then it may take them for somebody new, never for another member: whoever would be called there what somebody else was before does not get in, and nobody can say that it is right. Every other app of the organization is told our own id for them, the same at all that brought none. **So one person can have two ids in one organization,** and two apps that compare what they know do not find by the id that it is the same person. Whoever joins their data has to know that.
- *A password that nobody used in its time ends,* and the log of the organization that brought it says so. But an owner's stays while no other owner counts as able to get in, whatever this one has shown elsewhere, or its end in the log would tell that (R43). It ends once another owner counts, and an owner counts by an address only once they have said that it is theirs. The page with who has not come yet names such owners.
- *The letter of seven days* is for whoever the move made, who never signed in and has no role inside Hallkeep, when an admin starts it. When it is used that is asked again, and else it counts for an hour from when it was made.
