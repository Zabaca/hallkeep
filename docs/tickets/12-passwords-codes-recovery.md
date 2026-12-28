# 12. Passwords with a second step, codes by email, recovery

**Outcome:** someone who cannot use a passkey can still sign in safely, and someone who lost everything can get back without an admin being able to become them.

**Read:** ADRs 0002, 0007, 0008; `docs/research/console-and-pages.md`; `docs/design.md`; NIST SP 800-63B-4 for passwords.

**Owns:** in `signin`: `means.rs`, `sign_in.rs`, `recover.rs`, `home.rs`, `steps.rs`, `passkeys.rs`, `pages.rs` and their templates; `means.rs` and `signin.rs` in `core` and `store`; in `keys`: `passwords.rs`, `second_step.rs`; `crates/hallkeep/src/jobs/recovery.rs`, `tests/passkeys.rs`, `tests/pages.rs`; refusals R8, R10, R13, R24, R25 as far as passwords and codes go. A code that verifies an address (`email_codes`, purpose `verify`) is written here with the other codes.

## Build

- **Passwords:** argon2id, at least 12 characters, no rules on which characters, refused when on a list of common ones that ships with the program. Hashes from elsewhere (authentik's PBKDF2, bcrypt) can be checked and are replaced at the next sign-in, since ticket 36 brings them. Hashing runs apart from the web threads, with a limit on how many at once.
- **Second step:** an app's six digits (TOTP), each accepted once; ten recovery codes, each good once, shown once; a passkey counts for both steps. The state between the steps belongs to one browser and one person.
- **Codes by email** to a verified address, as a sign-in method an organization can allow: six digits, ten minutes, five tries, one use, tied to the browser that asked.
- **Recovery:** always to the person's own verified address, or a recovery code. An admin can start one and never sees the link. It is said on the page and by mail that a recovery happened. Whether old passkeys go on working is asked, not assumed.
- **A person's own means:** list, name and remove passkeys; set or remove a password; set up the second step. Each takes a `FullySignedIn`, fresh. The last way in cannot be removed.
- **Where a stricter organization wants more than someone has,** the page offers to set up exactly that, before the app opens. Today they are only sent to sign in again. It holds both ways: a password where a passkey is asked for, and the reverse (`decide_fully_signed_in` refuses both today).
- **Nobody learns who exists:** same answer, same work, same time, for a person nobody knows. Mail is sent after the answer.
- **The jobs of a recovery** (from 11; `core/src/jobs.rs`). What goes to the same place is one line, and a silence there has the whole line wait. A line is named by the app, else the organization, else the person, else the job's own key. So queue a recovery with `Whose::Person`, or with `Whose::Nobody` and a key of its own for an address that nobody has, and never with an organization: then what fails for one person holds up no other. Do not put the address in the key. In `jobs/recovery.rs` say `NotDone::refusal` only when the mail server's no is about this recipient or this letter: a 5xx to `RCPT TO` or to what follows `DATA`. All before that is `NotDone::silence`, whatever the number: no connection, a TLS connection that fails, a 5xx as greeting, a password of ours that it does not take (535), a sender that it does not take, and every 4xx. Those are our settings or its trouble, and a refusal would give up letters that nothing is wrong with. A refusal is tried again about a minute, an hour, six hours and a day later and then given up. Make sure that a code or link that has run out by then is not sent. While a mail server is away each recovery finds that out by itself; at most 8 of a copy's 32 places go to lines that failed.

## Done when

Browser tests go through each path, wrong turns included. A timing test over 200 tries cannot tell a known address from an unknown one. An organization that asks for two steps gets two, whichever way someone came in.

## Result

**Built**

- *Passwords,* argon2id with the numbers that OWASP names. At least 12 characters, not one of the 72,540 that people choose most, and not little more than their own name, address or place. Hashes of authentik, Django and bcrypt are checked and replaced at the next sign-in.
- *Hashing has a line of its own,* four at once at most, and one at a time for each person, whoever's page it is. A browser that knows its person goes first, and the networks of the others take turns, so whoever sends thousands waits behind themselves. Setting a password is counted as a try is.
- *Hashes from elsewhere have a second line,* two at once at most, whose work gives way to all other work (on Linux). Every try makes one hash of ours, whoever's address it is.
- *A wrong password is answered at a moment that is set when it comes in,* by how many came before it from the same network and by nothing that was looked at. One that is right is answered at once.
- *A second step:* six digits of an app, each good once; ten recovery codes, shown once. Between the two steps there is no session, only a row that belongs to one browser and one person for ten minutes.
- *Codes by email* to sign in, and to show that an address is somebody's. The address is looked up when the letter is written, after the answer.
- *Letters that anybody can ask for go by the clock.* Once a second 4 codes and recovery links are taken (25 until `letters-2`, 20 until `letters-by-hand`), and what came of them is written down two seconds later, all together. For an address that nobody has, the same is looked up, written down and put into a letter, which is thrown away. One that failed before takes no place from a new one.
- *How many letters go at once is what was set, whatever the mail server answers* (`letters-by-hand`). `fewer-connections` (PR 115) had let the number find itself, and it told who is known; why is in [10b](10b-limits-on-tries.md), in the last section. What a server says is only told on: 432 with words for too many connections is read as that (Exchange Online says it), and once an hour at most the log says which number to set, or only that this may be why after a 421 without such words (`mail/turned_away.rs`).
- *The usual number is 10, and was 50.* What servers take at once, as their makers say it: Exchange Online 3 for a mailbox (and 30 letters a minute), Postmark 10 (it asks for that), Mailtrap 10, an Exchange server of one's own 20, SMTP2GO 40, Postfix 50 for an address (half of its processes). With 50, one copy asks all but Postfix for more than they take, and then letters tell. With 10 it is only Exchange Online. The price is 3.6 new codes a second in place of 18 (Measured), which whoever has a larger server buys back by setting the number. With the 3 of Exchange Online as the usual number, everybody would get 0.9 a second.
- *What other work came to is written down when a copy stops,* as it was for codes: it waits up to two seconds for letters to admins, invitations and what apps are told.
- *They go in turn by network.* A letter gets its turn when its time has come (`jobs.turn`): one more than the last turn of its network, and none before the turn that goes out now. The last turns are kept beside the letters (`last_turns`) while they matter, so a network that had its turn goes behind all that did not, and whoever comes later waits for one letter of each other network at most. The turns are given where letters are taken, by one copy at a time, and not where they are asked for: many asks at once would get the same turn, and the ask would have one thing more to do. IPv6 counts by its /48 here, since one /48 has 65,536 networks. The limits on trying go by /64 as before. Letters that failed have turns of their own.
- *Places are set beforehand* (`Places` in `hallkeep`). Of `HALLKEEP_LETTERS_AT_ONCE` a fifth is for invitations and letters to admins, taken into account where work is shared out (`share_out` in `core`). Half of the rest goes each second: nine in ten for new letters, one in ten for those that failed before, which also get what the new ones leave. A new letter never gets a place that they leave, or its time would say whether one failed, which only one to somebody can. A letter to an admin whose organization has a mail server of its own does not count, or one such server that hangs would hold up everybody's invitations.
- *Recovery,* always to a verified address of the person's. The link shows one thing. Where an organization asks for two, or the person has a second step, the page asks for that step, or an admin has to have started it. `POST /people/{person}/recovery` starts one: the answer, the log and the database never have the link, and nobody starts one for a role above their own. The person chooses whether what they had goes on working. They are told by mail, and for a week on their own pages.
- *`/ways-in`,* a person's page about how they sign in. Where their organizations differ it says who takes what, and what one would ask for once something is removed. Every change takes a full sign-in from the last 15 minutes. The last way in stays, also when two are removed at once.
- *Where an organization wants more than someone has,* they are led to exactly that, before the app or the console opens.
- *What was shown before something was taken away begins no session.* Each person has a number (`people.means_version`) that goes up, behind the lock on them, in the change that takes away or replaces something that they sign in with. Whatever they show is looked at together with that number, in one statement: a password with its hash, a passkey with what is kept of it, a code by mail with whose address it went to, a second step as it is used up. A session begins, or gets more, only while the number is still the same, which is looked at behind the same lock. No clock is asked. The state between two steps keeps the number of the first (`first_steps.means_version`). The recovery links that wait end in the same change, and so does any second step that was begun.
- *Adding something changes no number:* a passkey, a first password, a first second step, an address. Nor does signing in on two devices at once.
- *A password that was replaced counts for nothing,* alone or beside a second step or a code. Whoever sets another takes such proofs out of their sessions in the same change, also of the one that goes on, so every question is answered without them and nobody compares times.
- *The key of a second step belongs to the session that began it* until it was shown to work. No other session is shown it or confirms it.
- No page but those with a passkey has a script. Every form goes on with 303.

**Measured**

- Known against unknown address, 100 of each, by the order of their times (Mann and Whitney; above 4 the test fails). Two runs: a code 1.27 and 1.61 standard deviations, a recovery 1.83 and 0.32. In a debug build on a busy Mac. It would see a difference of one millisecond among times that are scattered over two.
- By when one's own letter comes, after 12 others were asked for, with a mail server that takes 300 ms: 899, 899 and 898 ms in the middle for known addresses and two kinds that nobody has, at most 0.8 standard deviations apart (16 of each). At 1.5 s it was 1.6 (48 of each), at 3 s 0.4. When letters are taken as others end it is 4.8. Before the change one ask told, 30 of 30.
- The same with a mail server that refuses only the others (at most 0.8), with one that is away while they are asked for (1.4, and 1.6 between two kinds that nobody has), and with 100 asked for from one network and one's own from another (0.6; the longest wait was a second).
- The same once more with the turns as they are now: at most 0.5 (16 of each), with 8 letters at once 1.0 (1.1 between two kinds that nobody has). With a mail server that refuses only the others 2.1, 2.1 and 1.2 in three runs (16, 40 and 40 of each; up to 1.7 between two kinds that nobody has), and with 8 at once 1.1. With five asks for one address in the same second as one's own, 0.4 (30 of each).
- *Floods,* against the release build in a container, with a mail server that takes 0.3 s: how long somebody else's code took who asked after the flood. Each network is an address of IPv4; the first two also with a /48 of IPv6 each, with the same outcome. Before is the head of this branch before the turns were kept (65f6cd9).

  | Flood | Letters a second | Before | Now |
  |---|---|---|---|
  | 8,000 asks from 40 networks | 25 | not within 170 s | 0.5 to 1.4 s, 4 runs |
  | 26,000 asks from 26 networks | 25 | never (the reviewer) | 1.0 and 1.2 s |
  | 1,000 asks from one network | 1 | never (the reviewer) | 1.7 and 1.9 s |
  | 1,040 asks from 26 networks | 1 | not measured | 25.5 s |
  | 36,000 asks from 60 networks, going on meanwhile | 25 | not measured | 1.8 to 2.8 s, 3 asks |
  | 3,000 asks from 3,000 networks | 25 | not measured | 117 s |

- *With `letters-2`,* release builds, the mail server takes 0.3 s:

  | | Before | Now |
  |---|---|---|
  | 900 letters to admins of 100 organizations: most connections at once | 33 | 11 |
  | The same: all sent after about | 15 s | 30 s |
  | The same with 200 codes, a mail server that allows 10 and a setting of 10: turned away | 715 | 0 |
  | A first code through a mail server that turns first tries away, while 14,400 are asked for from 60 networks for nobody | not within 200 s | 15 s |
  | The same, 7,200 for known addresses, each of which fails at first | not measured | 34 s |
  | A code in the first flood, with a mail server that takes all | 1.8 to 2.8 s | 1.7 s |

  One's own new letter, with the others refused each time: at most 1.5 standard deviations (1.5 between two kinds that nobody has), 0.6 and 0.7 (with 8 at once) in three runs of 16 each. After letters to admins: 1.2, 0.8 and 1.1 in three runs of 12 each.
- *With `letters-by-hand`,* a release build in a container with a mail server that takes only so many connections. Each look has a program that began anew: one code for the target and some of one's own, and 20 s later three more of one's own. Counted is how often one of the first came late, and whether the three came together, for a target that is known and one that nobody has. The programs are the reviewer's:

  | Set | Server takes | A letter takes | Target and own ones | Late, known and nobody | The three, both |
  |---|---|---|---|---|---|
  | 3 | 3, and says so at the recipient | 0.3 s | together, 3 own | 0 and 0 of 6 | alike |
  | 3 | 3 | 1.5 s | own a second later, 3 | 0 and 0 of 6 | alike |
  | 10 | 10 | 1.5 s | own a second later, 9 | 0 and 0 of 6 | alike |
  | 10 | 3 | 0.3 s | together, 3 own | **4 and 0 of 6** | alike |
  | 10 | 3 | 1.5 s | own a second later, 3 | **6 and 0 of 6** | alike |

  So a number that is too high tells, by the letters that are turned away, and one that fits does not, while a letter takes less than about two seconds. Longer ones tell above all with 2 or 3 set, since one late letter stops the new ones at 2 and two do at 3. One's own code a second or more late, known and nobody (the reviewer): 2 set and 2.6 s a letter **8 and 1 of 8**; 3 set and 3.6 s **10 and 0 of 14**, measured before the change in the next point; 10 set and 2.3 s no difference. This is borne, and the README says it, with what helps: a mail server that takes letters at once and sends them on by itself.
- *What has ended is looked at before new letters are taken.* The other way round a letter that had just ended counted as late: 2 set and 1.6 s a letter 11 and 1 of 14, 3 set and 2.3 s 7 and 1 of 9. Now 1 and 0 of 10, 0 and 2 of 9. `means::with_few_letters_at_once_ones_own_comes_no_later_after_those_to_known_people` holds it.
- *What the number costs,* the same build, 0.3 s for a letter: how long one code took that was asked for after a flood for nobody. One look each:

  | Set | Flood | New code after |
  |---|---|---|
  | 3 | 2,400 asks from 40 networks | 42.8 s |
  | 10 | 8,000 from 40 | 9.8 s |
  | 20 | 8,000 from 40 | 4.4 s |
  | 50 | 8,000 from 40 | 0.6 s |
  | 10 | 3,000 from 1,000 | 273 s |
  | 10 | 7,200 from 60, and the server turns each first try away | 19.2 s |
  | 10 | none, but the server said nothing for a minute, with 200 codes waiting | 35.1 s, twice |
  | 50 | the same | 36.1 s |

  A code lasts ten minutes from when it was asked for. So with 10 a flood from some 2,100 networks keeps new codes from everybody while it goes on (by calculation), with 50 one from 10,800. Passkeys and passwords go on.
- Giving 5,000 letters their turn takes 0.2 s in a debug build, and a second without new ones 8 ms with 20,000 waiting, whatever Postgres counted last.
- After the mail server said nothing for a minute, with 200 codes waiting for known addresses, the next code came after 36 s (three times). The reviewer saw up to about 45 s.
- A mail server that takes 10 connections, with a setting of 50 (the reviewer of `letters-2`): it turned 240 away in 300 letters, and the last came after 62 s, 18 s before that change. None was lost or sent twice.
- By how many requests of one's own are answered in the 1.3 s after an ask, on a debug build with a quick mail server, 300 pairs twice: right in 53.8 and 52.0 of 100 (1.6 and 0.8 standard deviations). Before it was 56 to 58. That is not to be told from chance. In the first 50 ms something is left (below, Left).
- A wrong password for nobody's address, a hash of ours, one of authentik and one of bcrypt. On a Mac, alone 2.003 to 2.004 s and ten at once 4.44 to 4.46 s in the middle for all four, at most 1.02 standard deviations apart. On Linux with one processor, 2.004 s and 4.22 to 4.25 s, at most 1.06 apart.
- Someone else's try beside slow hashes from elsewhere, on that one processor: 0.18 s, and 0.13 s beside none. In two runs before it was the other way round, 0.20 and 0.24 s, 0.23 and 0.28 s. With both kinds in one line it is 0.36 s against 0.05 s on the Mac.
- Twelve people with hashes of authentik who come at once, all with the right password: the last one is in after 0.56 s on the Mac and 1.2 s on one processor.

**Decided**

- *A mailbox alone recovers nobody where two steps are asked for,* which is the usual rule. Otherwise whoever reads the mail would be the person.
- *An admin's word is for the links that admins started,* and only for their own organization. A link that somebody asked for themselves, perhaps at another address, gains nothing by it. Who belongs to two strict organizations needs an admin of each.
- *A second step that somebody set up is always asked for,* also where the rules want one step.
- *A code by email is also the second thing beside a password,* only to set up what is missing. It opens no organization that does not take it.
- *A new password in a recovery removes a second step that was not shown,* or they would be asked for what they have just lost. An app that was shown stays; the recovery codes go when they choose to remove what they had.
- *Asking for a recovery is counted apart from asking for a code* (`Try::RecoveryAsked`), and links of strangers apart from those of each organization. So nobody uses up someone's way back.
- *A link works from before its letter goes out,* since a letter can be read at once. It counts among the five that may wait once the mail server took it (`sent_at`), or one that is away would use them up.
- *A new password in a recovery signs out everywhere else,* also when they keep the rest, as it does on `/ways-in`. The page and the letter say so.
- *"Remove it" ends the apps too that would outlast signing out, and the keys for agents that go back to the person,* with those made by such keys. "Keep it" leaves both. The page says so and names the keys before the choice: up to five agents at once, more behind a click. ADR 0007 has why.
- *A key is a person's when it says that it goes back to them* (`goes_back_to`), also in `end_keys` of ticket 17. That one went by the agent before, and also ended what the agent had made with somebody else's key.
- *Such a recovery holds the person's organizations before the person,* the order of every change, so no key is made while theirs are ended.
- *Nobody starts a recovery for themselves* (`own_recovery`), from the console or with a key that goes back to them. The way out is another admin, or `hallkeep recover-owner`.
- *What someone has to sign in with has one answer* (`Has`), for the last way in, for what they are asked for next, and for whether rules leave an owner who can get in. A code by email is in it only where mail is sent, and a password only with an address that was shown to be theirs.
- *A wrong password is answered after two seconds.* With one, one of twelve people with hashes of authentik was turned away in CI, where a processor takes longer for them. One that is right waits for nothing.
- *New recovery codes take the place of those that the form was made for,* and of no others. So a page that is loaded again makes none, and says that they were shown.
- *A link of `hallkeep recover-owner` opens what no owner gets into.* Before, the owner made a passkey with it, was signed in, and was still kept out where only a code by email is taken and no mail is sent. Now such an organization takes a passkey too once they are back. Nothing else in its rules changes, the page says so before, and the log has it as the operator's. It happens only by a link from the machine itself, only for an owner, and only while no other owner gets in. Rules that nobody can meet or read are left alone: those are mended with a key from `hallkeep key create --owner`.
- *The program says at its start which organizations no owner gets into* (`owner_locked_out`, `rules_let_nobody_in`), and which command helps. It looks after it has started, so it holds nothing up.
- *Whoever cannot be helped by an admin is told of `hallkeep recover-owner`* in words that hold for everybody. The page of a link does not say whether they are an owner or whether there is another admin.
- *New recovery codes end the links that wait,* because an old code may have been typed on the page of one. They end no session. A sign-in that is halfway begins again, for the same reason.
- *Whoever started a recovery is told the same* whether or not the person has a verified address.
- *Rules that cannot be read* let nobody change anything by a detour.
- *The common passwords* are from SecLists (MIT, (c) 2018 Daniel Miessler), kept as the first five bytes of each hash. `scripts/common-passwords` makes the file. Such a short piece can refuse a good password about once in 15 million.

**Left**

- *Without a mail server* someone who is no owner and lost everything cannot come back, and someone with a password alone can set up a second step only within 15 minutes of setting the password.
- *Someone who signs in by code alone and joins a strict organization* needs a recovery that an admin starts.
- *Adding or changing an address* of one's own is not in this ticket.
- *The letters tell whether an address is known while the mail server is so slow that as many are late as are for codes and links* (8 with the usual setting, 40 while that was 50; it takes a server that needs some four seconds for each). Those to somebody that it refused are tried again, and a second try of one's own can show that there was another (R13 in `docs/refusals.md` says when).
- *Listening for days tells whether an address is known.* The handshake with the mail server, which a letter for nobody does not have, slows other answers for a moment: with five asks at once right in 61.5 of 100, some 50 tries. Borne; R13 in `docs/refusals.md` has the numbers.
- *Up to 40 codes and 40 recovery letters to one address* go out when they are asked for from 8 networks or more, and then it is 429 (60 networks at once: 40 answers and 40 letters of each kind). That is noise for whoever has the address, and borne.
- *Thousands of networks that are really separate,* with one ask each, are one turn, and whoever comes later waits for all of it: 117 s for 3,000. Borne.
- *A neighbour in the same /48 of IPv6* who floods holds up the others there, by all that they asked for before: the letters of one /48 go by their time.
- *Guessing a code by email* is bounded by the letters: five tries each, 40 letters and one more each 14 minutes for a person, over all networks.
- *A stranger with several networks can use up someone's letters.* That person then waits, or uses a passkey or a password. It is as 10b left it.
- *Someone whose hash from elsewhere was not looked at in time* is told once that the password is wrong, though it is right. That happens when other such hashes, or other work on all processors, keep it waiting for most of two seconds. Hallkeep goes on looking, so the next try gets in. Hashes that cost more than the limits in `passwords.rs` are not checked at all: those people need a recovery.
- *Someone whose own hash is still from elsewhere* waits in the second line when their password is right, and could tell by that, once, that others there have such hashes.
- *With one processor, whoever has a sign-in of their own* can tell from how long it takes whether the address that is tried beside it has a hash from elsewhere: 319 ms against about 490 ms (the reviewer). That lasts until the person of that address has signed in once.
- *The first morning after a move,* 100 people with the right password who come within 10 seconds: 86 to 89 of those with bcrypt were told at the first try that it is wrong, and none of those with authentik's hashes. Of 500 within 60 seconds on one processor it was 61. All were in by the fourth try (the reviewer). The page says to everybody who is sure of their password to try once more in a moment.
- *With one processor, 500 who come at one moment* do not all get in at the first try (below, Checked).
- *An address of somebody who belongs nowhere,* which a member shows by a code on `/ways-in`, still counts as taken. `hallkeep vouch` moves it.
- *The first signing key is made inside an open transaction,* a moment after setup (`rotate_keys_of`). If the program gets no processor for five seconds, twice in a row, Postgres ends both tries, and the next is a minute later. Until then `/oauth/token` answers 503 and no letter goes out. Seen once in 16 runs on a Mac at a load of 77, with the program held back and Postgres at 0.3 of a processor. It belongs to ticket 03, and nothing was changed there.
- *In a flood from 3000 networks* people with a hash from elsewhere hardly get in by password. A passkey, a code and a recovery work.
- *Whoever changes their password when Hallkeep is too busy* can be told so after it was changed. A session that rests on the password alone is over then, and they sign in with the new one.
- *Where the clocks of two copies differ,* whoever sets a password on one and joins an organization right after can be asked whether that password is theirs, though they just typed it. Nothing else about what was replaced goes by a clock.
- *Somebody new at an organization that takes only codes by email* makes a passkey to join, and then shows their address by a code, though the letter with the link would have been enough. The page of the invitation says so.
- *A passkey of an address that the installation had before* works nowhere now, so it is not asked about. If whoever runs it goes back to that address, it works again.
- *With a link that was passed on by hand* nobody joins with a password, also where nothing else is taken. They make a passkey, and are then asked to show their address and to set a password, as the page of the invitation says. Without a mail server that takes the operator's word (`hallkeep vouch`).
- *An admin's sign-in from hours ago can still change the sign-in rules to one step,* and then no recovery asks for two. Ticket 17 has it.
- *Taking the mail server away* where the rules take only a code by email keeps everybody out of that organization, until an owner is back by `hallkeep recover-owner` or there is a mail server again. Its other people then get in only with a passkey that they have.
- *With 44:* rules that take nothing but an outside login are passed over by the warning at the start and by such a recovery, as nobody can say yet who has one.
- *Not measured:* a flood of passwords against a release build, and memory while hashes from elsewhere are checked too, which take up to 64 MiB each.

### The join with 13

Its own commits begin with 80d7af0, the merge of `13-people` at abe4567 into d9714c2. All after it on this branch belong to it too, and get a review for themselves.

**Built**

- *The mail files are 13's.* `start_recovery` answers `no_mail_server` where whoever runs Hallkeep has named none, and starts nothing.
- *A password for somebody new,* beside the passkey or alone where an organization takes no passkey, when the link came by a letter of the installation. Only such a link shows whose the address is. Each hash is counted by the link and waits among those of its network.
- *A code by mail shows an address to be somebody's that an organization shows of them,* on `/ways-in` and on the page of their apps, for each that does not count yet. To show it is to give it. Where an organization takes a password or a code, someone without an address is led there first (`SetUp::Address`). The page that asks to join says nothing of it any more: it asks one thing.
- *Whatever takes an address away ends what came of it* (`take_back`): the recovery links that wait, codes that are on their way, what was begun, and all sessions but the one that joins. So `hallkeep vouch --take-back` signs them out.
- *Whoever joins another organization is asked about all that lets somebody in as them.* An admin of theirs can have got in as them: by a letter that they passed on, by the mailbox, by an address that has gone over since. Three such ways were found one after the other, so it does not matter any more how something came about. What counts is what this person has just shown, and what else lets somebody in as them (`WaysIn::besides` in `core`). Never asked about: the passkey that they used, which the proof of the session names (`session_proofs.passkey_id`); the password, when they typed it; the digits or a recovery code, when they typed those; and the address that was invited. Where another passkey is a row, the page says that the one they just used stays, since everybody's first has the same name. Everything else is a row of its own: every other passkey with its name, when it was made and last used, the password, the second step, every other address that counts. Nothing is ticked.
- *What is not ticked stops working in the same change,* with the links and codes that are on their way to an address that goes. It is in every organization. Before that a short page says "This stops working", with "Go on" and "Back", which keeps the ticks. It is a button with a form: no link can tick anything. When something is new, all of it is asked again and nothing is ticked.
- *Joining ends every other session of theirs,* whatever they tick. An admin who got in as them can have removed what they used, and then nothing is left to ask about. The page says "On your other devices you sign in again." where there is another session, and their log has `signed_out_elsewhere`. All that was begun as them ends with it:

  | Begun before they join | What refuses it |
  |---|---|
  | A sign-in that waits for its second step, or whose answer is under way | `still_counts` in `start_session` and `start_session_after`: `means_version` has gone up |
  | Showing something more in another session | `open_session` in `step_up`, and `still_counts` before it |
  | A recovery link, also one whose page is open | `end_recovery_links`; `recover` looks for it again behind the lock |
  | A recovery that an admin started and whose letter is not made yet | nothing: the link goes to their own address, and an admin's word is judged again in `recover` |
  | A second step that was begun | `forget_begun_steps` |
  | A code to sign in, sent to an address that they do not keep | `take_back` uses it up, and `person_at` finds nobody there when it is typed |
  | The same, to one that they keep | nothing: whoever types it reads that mailbox now, and they said that it is theirs |
  | A code to show an address, a passkey that is being added, any change on `/ways-in` | `fresh_to_change`: the session is over. `change_means` looks again behind the lock |
  | Joining somewhere else, or here, in another session | `as_shown`; behind the lock `is_by`, which finds the session over |
  | An app's sign-in that waits for an answer | `last_session` in `start_app_session` |
  | An app's code that was given out and not used, and what the app holds by that session | `sign_in_is_over` |
  | An app that outlasts signing out | goes on, in the organization in which it was opened, and opens no other |

- *A page whose button needs the script and lost it* comes back as it was (refusal R30), with what they ticked or chose: what stops working when they join, whether the old ways in stay when they recover, and where they were going. The form has the names of the plain ones, so the page takes it as any other form.
- *An address that was given up* counts again by a code, on `/ways-in`. Without a mail server it takes `hallkeep vouch`, and the short page says so. `vouch` then says when the person gave the address up and that only they can say it is theirs after all, and does nothing without `--yes`. With `--json` it is `gave_it_up_at`. They are not in the way of somebody else who has the address (`person_emails.given_up_at`).
- *That somebody gave an address up is in the log* as `address_given_up`, with the address: in their own entries, and in each organization that shows it of them, as something that they said. No other learns of it, nor the one that they join. `address_taken_back` is only what whoever runs Hallkeep did.
- *Where a code by mail is all that an organization asks for,* the page says that whoever reads the mail of the invited address can get in there as them, when that address counts as theirs. When it does not yet, no code goes there, and the page where they show it says the same.
- *Recovery codes that stop working are in the log* as `recovery_codes_removed`, with the reason: they joined an organization, came back by a recovery, or removed the second step. Like all about a person's own sign-in it is in their own entries and in no organization's. No page shows those yet.
- *What is new since the page was shown* is not on the form, so nothing is done and the page is shown again. The store looks behind the lock on the person.
- *Whoever has one passkey, signed in with it and has nothing else* is asked nothing: a page with one button.
- *Nobody joins their last way in away.* If nothing would be left to sign in with, or nothing that the organization takes, they make a passkey, and the same short page says so.
- *Whoever joined by a link that was passed on* is told on the page of their apps that no app gets their address, with one line for all addresses, below the apps, and a button for each that sends a code when there is a mail server. What a code means, that whoever reads the mail there can get in as them, is said where it is typed. The page of an app that asks for more says it too. The page of the invitation says what else the organization asks for where a passkey is not enough.
- *Recoveries that an admin starts* count with the letters to one address, 5 a day. The answer looks only at what the organization itself shows and did.
- *An address that counts as somebody else's* stays theirs after the right code, and the page says what to do.
- *Names that a mail program could make a link of* stand in no letter, also those of recoveries (`could_be_a_link` and `greeting` in `core`).
- *A link that may have been sent counts among the five.* When the same asking sends another, the older one ends. What is over is not sent again.
- *Whoever belongs to no organization any more* is not opened by their mailbox alone. `/recover` says the same as to everyone, and the letter says that they need an invitation. An invitation to their address asks: sign in as they did, or "I am new here, or cannot sign in that way any more". The second is a page of its own, like that of somebody new, and makes a new person, with their own id in every app. A mailed link shows who reads the address now, so it goes over to them in the same change: the one before loses it, is signed out, and what was on its way there ends. Of 50 who take it at once, with two invitations and beside the one before, one does.
- *`hallkeep vouch`* moves an address in the same way from somebody who belongs nowhere, and says so before `--yes`. Not from somebody who is disabled, as with an invitation: the operator reads that they are, and that `--take-back` is the way if they know better.

**Decided**

- *The address that was invited is not asked about,* also when it counts as theirs already. The organization that they join chose it.
- *A passkey is not asked about only when the proof names it.* An only passkey with a proof that names none is asked about: theirs can have been removed, and then the only one is somebody else's. Such a session is one from before this change, and no installation has any.
- *What they showed is what this sign-in rests on,* and nothing older from the same session: somebody else can have used the browser before.
- *A code by mail names no address,* so whoever signed in with one is asked about each, but the one that was invited.
- *A second step is a row,* though it opens nothing alone. Whoever holds it gets in as them beside a mailed link or a password, which is what an admin who reads a mailbox lacks. The recovery codes go with it. They are a row by themselves only when they were made another time than the app whose digits were typed: whoever set the app up saw the codes of that moment, and new ones are seen by whoever asks for them.
- *Keys are no row.* A key of a person or of an agent opens the organization in which it was made and no other, so it does not open the one that they join. *Nor are sessions:* nobody could tell theirs from another's by a browser and a time, so all the others end. *Nor addresses that do not count,* by which nobody gets in.
- *A row for a passkey has its name, when it was made and when it was last used,* and not the device: Hallkeep keeps nothing that tells it.
- *Joining waits in the line of the organization that is joined,* though it takes something away. Whoever it signs out does not belong there, so they cannot fill that line. When it is full nothing is changed, and they try again.
- *A recovery link and a code by mail carry no number of their own.* The change that takes something away ends every link that waits in the same transaction, and a recovery looks for its link again behind the lock. A code says who reads a mailbox at the moment that it is typed, so whose the mailbox is and the number are read then, in the transaction that uses the code up. Whatever takes an address back uses up its codes and waits for that one, so a code never signs in whoever gets the address a moment later. When the code is asked for nobody is looked up, or the time it takes would say who exists.
- *Recoveries do not wait for the 200 letters a day of an organization,* though they count among them: nobody stays out because many were invited.
- *Someone who owns or helps to run an organization* goes to the console after joining, which says nothing of their address. The page of their apps does. A way there from the console is for 22.
- *A mailbox changes hands,* such as reception@, and does not say who had it before. So whoever left and has only the mailbox comes back as somebody new, and apps do not know them from before. A link by mail with their second step still opens who they were: the step is theirs and not the mailbox's. So does a code by mail with their password. A code alone begins a session that joins nothing and changes nothing.
- *Somebody whom whoever runs Hallkeep disabled* keeps their address, also when they belong nowhere. An invitation to it says that somebody signs in with it.
- *No organization is told that an address went over.* Its log says that somebody joined. That the one before was signed out is in what the installation keeps of them.
- *An organization's log says that somebody is kept out* also when a code could show their address, since they may not get what is sent there.
- *To show an address, the page looks whether it is one that they may show,* and the job that sends the code does not look again.

**Checked**

- *Mutants in CI, at bf4b03e:* 1157 broken lines. 773 were caught, 284 did not compile, and no test noticed 74. CI's limit of 200 minutes cut one share off before it had judged the last 26. Those were broken by hand on a Mac: 8 cannot compile, by their types, and 3 of the other 18 went unnoticed. All 77 are dealt with: most by tests, eight because what they broke did nothing and is gone, and one (`argon2`) is left out in `.cargo/mutants.toml` with the reason. Each new test was seen to fail with its line broken. Mutants did not run again on what changed after that.
- *500 people with the right password at one moment, with 42,000 addresses,* by a release build in a container, its database on the same processors, on a Mac that had other work. Three rounds each, hashes of ours. With two processors all 500 got in at the first try, the last after 5.7 to 7.3 s. With one it was 383, 445 and 329. The others were told after about ten seconds that too many sign in at once: the hashes alone take that long there. Without the index on addresses it was 500, 500 and 438 with two, and 231, 203 and 274 with one.
- *A look-up by address* reads 1 to 12 rows of 50,000. Before it read all of them, and all three times when an address was taken back.
- *The pages at 360 px, walked in a browser,* with all words on the page counted. Before is what the second review counted.

  | Who | Page | Before | Now |
  |---|---|---|---|
  | Somebody new | the invitation | 82 | 80 |
  | Somebody whose address was another's | which of the two they are | 101 | 71 |
  | | "I am new here" | 143 | 88 |
  | A member with one address joins a second organization | the page that joins, 1 row | 219 | 69 |
  | | what stops working | none | 25 |
  | | their apps, with two addresses to show | 158 | 63 |
  | The same, invited at the address that they have | the page that joins, no rows | 79 | 41 |
  | Three other addresses, and a password typed just before | the page that joins, 3 rows | 261 | 86 |
  | | what stops working, all of it, with a passkey to make | 212 | 61 |

  On the page that joins it is eight words more where somebody is signed in on another device, six where another passkey is a row, and ten where a code by mail is enough. Ten of all of them say until when the invitation works, which 13 has on both of its pages: they came with the join with main. They, and those two of what stops working, are counted from the text, not walked again.

- *0015 and 0018 (ticket 17) after 0019* are no problem for a database that has 0019: the store runs whichever steps are missing, and they touch other tables. Tried with both as they stand on 17's branches: the schema is the same to the letter as when all run in order.

- *Grafana 13.4.1 and an address that went over:* it refuses the new person with "User sync failed" until an admin there has removed the old one, and then lets them in. The same run shows it, and `examples/grafana/README.md` says it.
- Grafana in containers, by `scripts/test-containers grafana.spec.ts` on a Mac: the owner of another organization is invited, joins, shows the address by a code, and Grafana has that address. *Not run on Linux,* where the test finds the machine at the gateway of the network.

**Added for the console (23)**

- *A person shows the recovery that somebody here started for them last* (`recovery`): since when, by whom, and until when its link works if the letter went out at once. It is told from the log and goes by the time alone. That no letter went out, or that the link was used, would say whether the person has shown an address to be theirs, also in another organization. For the same reason it does not say that an admin of another organization is needed beside: that is in the letter, for the person.
- *`DELETE /people/{person}/recovery` stops it,* for whoever may start one: a letter that waits does not go out, and no link works that this organization started. What the person asked for themselves goes on, and so does another organization's. The answer is the same whether there was anything or not. The log says that one was stopped only when one was started here in the two days before, and never whether there was a letter or a link. A letter is given up when a try fails after a day, the next try can be some hours after the last one before that, and the link in it works for an hour more. In theory a letter can outlast the two days, when several kinds of failure follow each other or Hallkeep was switched off for days: the stop ends its link then too, and the log has no entry of it. Whoever has more to say here is out of reach, as with starting, also for a key that an owner made: it goes by its own role. The person themselves may stop what others began.
- *A link that is being kept in the moment of the stop* does not work after it: whoever sends the letter holds the job until the link is kept.
- *Left:* while the mail server is away a letter waits for a day and up to some hours more, and its link works for an hour from then on. After the first hour the person shows no recovery any more. Stopping works all the same. For later: `hallkeep person recovery start` and `stop`, since the command can do neither.
