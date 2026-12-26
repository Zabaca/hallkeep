# 13. People, invitations and mail

**Outcome:** an admin or an agent adds a colleague by address, and that person is in within two minutes.

**Read:** ADR 0002, `docs/design.md`.

**Owns:** `invitations.rs` in `core`, `store`, `api` and `signin`, with its own templates; `mail.rs` in `core`, `store`, `api` and `hallkeep`; `people.rs` in `store`, `api` and `cli`; in `hallkeep`: `jobs/letters.rs`, `links.rs`, `tests/setup.rs`, `tests/parts/mail_and_invitations.rs`; `examples/`; refusals R12, R14, R19 as far as invitations go. That someone verifies an address with a code is 12's, and here is only the link in an invitation and the operator's word.

## Build

- **Invitations:** to an address, with groups and a role not above the inviter's own. A link good for seven days and for one use; sent by mail, or shown once to be passed on by hand when no mail is set up. Someone who is here already accepts with their own sign-in and does not make a second self. An invitation can be ended and sent again; sending it again ends the one before, so both go through `take_away`.
- **An address is verified** only by a link or a code sent to it. An invitation passed on by hand verifies nothing. The owner made at setup gets a way to verify theirs. **Without mail too:** an app gets no `email` for an unverified address, and Grafana, like many, then lets nobody in, so a new installation without mail would fail at its first app (found by 07, whose example has a stand-in to be taken out). Whoever runs the machine can vouch for an address there, by a command that is written in the log; an organization's admin cannot, because the address counts in every organization.
- **People in the API:** invite, list, show, change the name and address an organization shows, end a membership, begin one again. Beginning again is by invitation, brings no old groups, access or outside login back, and keeps the id apps know the person by. Ending one answers with the keys that do nothing from then on: `Tx::end_membership` gives them, and `KeyLessShown` in `api/src/organization.rs` shows them, as when a role is taken (14). The keys someone made before they left stay shut when they come back.
- **Mail:** SMTP by settings or variables, with TLS required unless switched off by name; a test message that says in plain words what is wrong. Text and simple HTML, no pictures or tracking. Every link from the stored issuer. Sending is a job. All letters of an organization are one line (11), since they go to one server. So say `NotDone::refusal` only when that server's no is about this recipient or this letter (a 5xx to `RCPT TO` or to what follows `DATA`, as for an address that does not exist): a refusal holds up no other letter, and is tried again about a minute, an hour, six hours and a day later. All before that is `NotDone::silence`, whatever the number: no connection, a TLS connection that fails, a 5xx as greeting, our password not taken (535), our sender not taken, and every 4xx. A letter of the installation itself belongs to no organization: queue it with `Whose::Person`, or with `Whose::Nobody` and a key of its own, and each has a line to itself, as 12 says of a recovery.
- An organization's own mail settings can be removed (`MailSettingsRemoved`, through `take_away`), and that is the quick way to stop letters going through a server that somebody else put there.
- Without mail everything still works by links that are passed on, and says so.
- **Another organization** (left by 14): whoever runs the machine makes one with a command, `hallkeep organization create`, with a link that invites its first owner. Until 42 there is no other way to have a second one. An existing person can be that owner; the answer does not tell whether the address belongs to someone.
- **Before that command: apps that are slow, in many organizations** (left by 11). Organizations take turns, so 20 of them with 20 silent apps each, or each with one that takes 9.5 seconds to answer, hold up another by 10 to 20 seconds. The wait grows with their number all the same: a copy tells 16 apps at once, 8 when they were silent the last time, and each may take 10 seconds. Measured: 20 such organizations cost another up to 20 seconds, and 200 up to 133. Cure it before strangers can have organizations: a shorter time for an app that was slow the last time, or more places.

## Done when

A test mail server receives an invitation, and a browser goes from its link to signed in to an app. The same for someone who already belongs to another organization. No answer tells an admin that an address is known elsewhere.

## Result

Built 2026-12-25. An admin or an agent invites somebody by address, a letter or a link that is passed on brings them in, and whoever runs the machine can make another organization and say whose an address is. The commands are `hallkeep person invite|change|end`, `invitation list|show|send-again|end` and `mail show|change|test|remove`, each with its route in the API, and at the machine itself `hallkeep organization create`, `vouch` and `test-mail`.

**Tried with the real program**

| What | Outcome |
|---|---|
| From `person invite` to signed in to an app, by the letter's link, in a browser that a test drives | 0.8 and 2.5 s in two runs. No person was timed, and the mail server was on the same machine, so this is what Hallkeep takes of the two minutes and not what a person does |
| The same for someone who belongs to another organization | joined with the passkey they had, and still one person |
| 50 who use one link at once | one joined, in the store and through the pages |
| Grafana 13, with the stand-in taken out of the example | signs in with the address that `add-grafana` vouched for |
| Another organization's app while 20 organizations have silent or slow apps | told at once. Before, up to 20 s |
| The same with 200 | at most 6 s the first time and none after that, on the test's clock. Before, up to 133 s |
| A mail server's name that leads to a public address and to one inside by turns, 500 connections, with a DNS server made for it | asked for once for each connection. 250 went to the public one, 250 were refused, and none came to the one inside. A name that has both at once only ever led to the public one |
| A mail server that hangs up after each letter, or in the middle of it | one copy, and the next two hours later. Before, 4 copies in 5 minutes |
| One that says yes after 50 s, with the program | one copy, which counts as sent. Before, 4 in 7 minutes |
| A role taken from the inviter while their invitation is accepted, each of the two first | whichever holds the organization first counts. An invitation that comes second gives nothing |

**Decided here**

- *What an invitation gives is judged when it is accepted.* It gives no more than whoever made it may give at that moment. If they lost the role, left, or came back after leaving, the link is over. One that an agent made is `suspended` when the agent's key was ended or replaced, and sending it again cures that. A key that ran out by itself still counts. The invitation says why it is suspended and what to do, and a letter that waits is not sent with a link that does nothing.
- *Whoever comes back is asked to be who they were.* When somebody left the organization with the address that is invited, `person invite` says so (`begins_again`), and the page offers signing in first and a new passkey second. The organization knows that from its own list, and nothing is said of an address that is known elsewhere. Whoever takes the second way is a new person. If the first one still has the address, `vouch` says `address_taken` and how to take it back.
- *A letter that may have arrived* is neither sent nor refused (`Met::Unsure`). From the first line of it on, only a clear answer of the mail server is a yes or a no. Hallkeep waits a minute for it, sends the letter twice more at most, two and six hours later, and counts each time in the limits. Without room for another copy there is none. The invitation says to ask the person first.
- *A refusal at the recipient* is taken as about us when the mail server says that it does not relay, or does not take our sender, by its second number (5.7.x, 5.1.7, 5.1.8), by 530, 535 or 554, or in words. Then all letters wait, as they do when it is silent.
- *Nobody joins by opening a link.* Someone who is signed in is shown who would join, and the button is good for that session alone. It takes a sign-in from the last 15 minutes.
- *A verified address* comes from a letter of the installation's own mail server, to somebody new, or from `hallkeep vouch` (ADR 0002). An organization's own mail server verifies nothing, because its admins may read what goes through it. Someone who is here already gets no address verified by joining. The owner made at setup uses `vouch`, or a code by mail (12).
- *An app is told what the organization shows* through which the person came: the name, and the address once it is verified for that person. Until then it is told their oldest verified one, or none, and the page to join says which before they press the button.
- *What an answer tells.* No admin learns that an address is known elsewhere: it is not looked up when they invite, so there is no time to measure either. The page behind a link says it only when the installation's own letter brought the link. `organization create` does not look, so it cannot say.
- *An organization's own mail server* is reached only at port 25, 465, 587 or 2525, and only at public addresses. **An installation in a private network** names that network in `HALLKEEP_OUTGOING_NETWORKS`, which then counts for apps as well. The operator's own mail server may stand anywhere. A new host, port or kind of security needs the password again, so it goes to no other server than the one it was given for.
- *A letter for an organization's own mail server goes no other way.* When that server is removed, what still waits for it is over, and the invitation says to send it again. Sent again it goes through the installation's, is counted there, and verifies an address as such a letter does. What the installation's server answered is not told to an admin, only that it did not take the letter.
- *`vouch` says whose address it is,* and does it with `--yes`: an admin can invite any address and accept that themselves. `--take-back` undoes it, also for an address that a letter verified.
- *`recover-owner` takes `--organization`* beside `--address`, because an organization can show any address of its people, also that of another's owner.
- *Limits:* for each organization 500 open invitations, 200 letters a day (`HALLKEEP_MAIL_LETTERS_A_DAY` makes it more or less), 5 a day to one address, and 20 test letters an hour. The last is counted by each copy of the program for itself.
- *Slow apps* have places of their own. A job that takes longer than a second gives its place to another and goes on among the slow ones, and all that goes to apps of that organization counts as slow for an hour. So there are 64 places for whoever is quick and 128 for whoever is not (`share_out` in `core`). Each copy of the program finds out for itself who is slow, and one that starts anew knows of nobody.
- An invitation is removed three weeks after its time. The audit log keeps who invited whom.

**Left, and weak**

- **Somebody new can join only by making a passkey,** also where the organization takes passwords, because passwords are 12's and are not in this branch. Where an organization takes no passkeys, they join and then lack a way in that counts there. 12 has the check and the storing of a password ready for this page (`means::new_password`, `set_password`). Whichever of the two is merged second joins them.

- A mail server that refuses one address with 5.7.x or 554 is taken to refuse all. Until something gets there, others wait: seconds at first, and up to a minute for a letter that was never tried. An admin could cause that by inviting such an address.
- Someone who left, is invited by a letter to an address that they had verified, and lost their passkey cannot make a new one on that page. They recover by mail (12), or whoever runs the machine takes the address back.
- Nothing but Hallkeep's own log and the invitation says that a mail server does not confirm letters.
- What an organization and its people are called stands in letters from the installation's own server. An admin can write something misleading there, within the limits above, but nothing that a mail program makes a link or a number to call of: then the letter says "an organization", or leaves the name of whoever invites out.
- The test letter tells an admin whether a mail server is not public (`mail_not_public`) or was not reached. So they learn whether a name leads inside, though not where, 20 times an hour.
- `vouch` knows only addresses that somebody gave as theirs. One that an organization only shows of someone who was here before is verified by a code to it (12).
- If the link of a first owner is lost, `hallkeep key create --owner --organization NAME` and `hallkeep invitation send-again` make another. `organization create` says so.
- Nothing ends the last owner's membership, so the browser test of Grafana still does that in the database.
- `busy::an_office_behind_one_address_signs_in_at_once` failed once in three runs, with the machine's load at about 100: five of 500 were told to wait two seconds. It passed alone, and in a second run of all 16. Nothing here changes how tries are counted.
- Not checked: a mail server of a real provider, and how the letters look in mail programs.
