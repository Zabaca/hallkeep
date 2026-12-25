# 13. People, invitations and mail

**Outcome:** an admin or an agent adds a colleague by address, and that person is in within two minutes.

**Read:** ADR 0002, `docs/design.md`.

**Owns:** `invitations.rs` in `core`, `store`, `api` and `signin`, with its own templates; `mail.rs` in `core`, `store`, `api` and `hallkeep`; `people.rs` in `store`, `api` and `cli`; in `hallkeep`: `jobs/letters.rs`, `links.rs`, `tests/setup.rs`, `tests/parts/mail_and_invitations.rs`; `examples/`; refusals R12, R14, R19 as far as invitations go. That someone verifies an address with a code is 12's, and here is only the link in an invitation and the operator's word.

## Build

- **Invitations:** to an address, with groups and a role not above the inviter's own. A link good for seven days and for one use; sent by mail, or shown once to be passed on by hand when no mail is set up. Someone who is here already accepts with their own sign-in and does not make a second self. An invitation can be ended and sent again; sending it again ends the one before, so both go through `take_away`.
- **An address is verified** only by a link or a code sent to it. An invitation passed on by hand verifies nothing. The owner made at setup gets a way to verify theirs. **Without mail too:** an app gets no `email` for an unverified address, and Grafana, like many, then lets nobody in, so a new installation without mail would fail at its first app (found by 07, whose example has a stand-in to be taken out). Whoever runs the machine can vouch for an address there, by a command that is written in the log; an organization's admin cannot, because the address counts in every organization.
- **People in the API:** invite, list, show, change the name and address an organization shows, end a membership, begin one again. Beginning again is by invitation, brings no old groups, access or outside login back, and keeps the id apps know the person by. Ending one answers with the keys that do nothing from then on: `Tx::end_membership` gives them, and `KeyLessShown` in `api/src/organization.rs` shows them, as when a role is taken (14). The keys someone made before they left stay shut when they come back.
- **Mail:** SMTP by settings or variables, with TLS required unless switched off by name; a test message that says in plain words what is wrong. Text and simple HTML, no pictures or tracking. Every link from the stored issuer. Sending is a job. All letters of an organization are one line (11), since they go to one server. So say `NotDone::silence` only when that server cannot be reached, is too slow or asks to try later (4xx), and `NotDone::refusal` when it does not take this one letter (5xx, an address that does not exist): a refusal holds up no other letter.
- An organization's own mail settings can be removed (`MailSettingsRemoved`, through `take_away`), and that is the quick way to stop letters going through a server that somebody else put there.
- Without mail everything still works by links that are passed on, and says so.
- **Another organization** (left by 14): whoever runs the machine makes one with a command, `hallkeep organization create`, with a link that invites its first owner. Until 42 there is no other way to have a second one. An existing person can be that owner; the answer does not tell whether the address belongs to someone.
- **Before that command: apps that are slow, in many organizations** (left by 11). Organizations take turns, so 20 of them with 20 silent apps each, or each with one that takes 9.5 seconds to answer, hold up another by 10 seconds. The wait grows with their number all the same: a copy tells 16 apps at once, 8 when they were silent the last time, and each may take 10 seconds. By that count a hundred organizations with a slow app cost another about a minute, and a thousand about ten (worked out, not measured). Cure it before strangers can have organizations: a shorter time for an app that was slow the last time, or more places.

## Done when

A test mail server receives an invitation, and a browser goes from its link to signed in to an app. The same for someone who already belongs to another organization. No answer tells an admin that an address is known elsewhere.
