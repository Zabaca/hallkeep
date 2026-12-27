# 18. Explain this sign-in, and try one

**Outcome:** "I can't get in" is answered in one look, by an admin, a helper or an agent.

**Read:** tickets 06, 11, 14 and their results; `docs/research/console-and-pages.md`.

**Owns:** `explain.rs` in `core`, `store`, `api` and `cli`; `crates/oidc`; `crates/hallkeep/tests/parts/explain.rs`.

## Build

- **Explain:** from the reference on an error page, or a person and an app, the steps in order (the app's request, who signed in and how, what the organization asks for, access, what the app was sent, whether it fetched its token), where it stopped, why, and the fix, with the command that does it. What an app sent is set beside what is registered, with the difference pointed out: a slash, `http`, a port.
- **What if:** the same for someone who has not tried, through the decision itself and without making anything.
- **Try it:** an admin signs in to an app as themselves, up to the moment the app would be told, and sees the claims it would get. Nothing is issued. It works before anyone was given access, and says what others would see.
- **The faults an app reports** (a wrong secret, a code sent twice, a wrong address to return to) are kept with the sign-in they belong to. Secrets, codes and tokens are never kept.
- An organization sees its own people's sign-ins and nothing of what they do elsewhere. The reference of a sign-in through another organization, or of nobody's, is answered like one that does not exist. The owner of an app sees what its app sent, also when it was opened through another organization, but not who that was beyond what the app is told.
- **What a stranger can cause** (an address made up, a million wrong requests) fills neither the table nor the log, is bounded for each network and app, and goes with the other old rows.

## Done when

For each reason in `Reason` and each refusal of the token endpoint a test brings it about and reads the right explanation and fix. The fix, when run, makes the same sign-in work.

## Result

**Built**

- *Explain:* `GET /api/v1/organizations/{organization}/explanation`, and `hallkeep explain`, from a reference or from a person and an app. It says the steps in order, where it stopped, a code that never changes, why, what the app was told, what was sent beside the nearest registered address, whether it is mended by now, and the fix: who does it, whether the caller may, and the requests or commands ready to be sent. Whoever may read the log may ask: auditor, helper, admin and owner (`docs/roles.md`).
- *It is told from what decided.* A sign-in that happened is read from the audit log, which has the `Reason` or the fault as it was found. What would happen now is asked of `judge_opening`, which is the decision. Each `match` over `Reason` and `RequestFault` names every one, so a new one does not compile before it has its step, its words and its fix.
- *Three things are kept apart,* since each can be true without the others: what happened, which is the entry in the log; whose it is known to be; and what stands in the way now, which is asked of the decision. A request that came without anybody is told beside the person's own and never as theirs, and what there is to do is for what stands in the way now. With somebody it is known whose browser brought it, and still not that the app wrote it: any page can have such a link.
- *What ended a sign-in* is looked up when an app comes for one that is over. An entry that names the sign-in is sure: a refresh token or a code that came twice, a code that was sent wrongly, a sign-out in the app or by it. What to do is then for that, so an app that ends its own sign-ins is told what to mend and not to sign in again. Otherwise it is looked at what was taken from the person or the app while it lasted, and nothing that came after its end is given as the cause. Where the log has nothing, it is said that it is not known: that somebody signed out of Hallkeep is in no organization's log. "Nothing is set up wrong" is said only when the log has an end that is nobody's mistake, or the sign-in was only too old, and the app has got its tokens as it is set now.
- *What if* is the same question for someone who has not tried.
- *Try it:* `/oauth/try` and `hallkeep try APP [--sent ADDRESS]`. Someone who looks after an app opens it as themselves and reads the first thing that is wrong with what it asks for, or the claims that it would get, and what stands in their own way and in that of others. The request is read by the same functions as a real one. No code, token, admission or entry is made, and nobody is sent to the app.
- *The faults that an app reports* are in the log with the sign-in they belong to (`sign_in`), where the app came with them (`asked_at`) and what it was answered (`told_app`). Of an address only what is known to be harmless is written: the scheme, the host, the port, and those words of the path and names in the query that the app's own addresses have too or that apps commonly use. `...` stands for the rest. A `client_id` is written only when it looks like one of ours, because an app can be set up with its secret there. Of every other value, such as a scope or a `response_type`, only the words that Hallkeep or other login servers have are written, and of the rest how long it was.
- *Migration 0016* drops `sign_in_steps`, which nothing ever wrote to. The version before cleans that table up, but it refuses to start on a database that a newer one has changed (`store/src/setup.rs`), so there is no way back that this would break. It also adds two indexes, with which the last sign-in is found that an app came for.

**Measured** once, in a debug build on a busy machine, in a Postgres of its own, with 200,000 faults of one app and 200,000 sign-ins of one person to it in the log: an explanation by person and app took 7 to 19 ms, and one by reference 3 to 6 ms (45 and 16 ms the first time). Each lookup reads at most 1000 entries that an index finds: the newest, or of what is about one sign-in the oldest, since what was wrong with its code comes first and an app can go on asking for ever. With 300,000 entries about one sign-in that was over, it took 83 to 94 ms by person and app and 59 to 91 ms by reference. With 100,000 sign-ins in front that nobody came for it took 80 ms. A sign-in writes nothing more than before but two more fields in the entry it had, and its place in the two indexes. When a request is wrong, the session of the browser is looked up too, and nothing for one that is right.

**Tested**

- Each of the 9 reasons and the 27 faults is brought about as an app or a person does it, explained by the command, and what that prints is typed into a shell. Then the same sign-in works. What is not done in Hallkeep, the test does at the app or as the person. Three are in no organization's log, so their reference is answered with what else to ask and not with an explanation of their own: `person_disabled`, `another_way_missing` and `app_unknown`. Two reasons are mended in the test with SQL, because Hallkeep has no command for it yet: a person who is disabled, and a membership that ended.
- For random rows: whoever mends a reason gets further or in, and never back to a step before it. Only someone who may read the owner's log tries an app.
- What a stranger sends about an app that works, and what was so then and is not now: access taken away, an app turned off or removed, a code that has expired since.
- By hand, with `--help` alone, six broken set-ups on a real server. Again after 10b was joined, with the app off, a wrong address, no PKCE and no access at once, and a refresh token used twice: every command that was printed did what it says. What stopped me is changed: the bare command says what it wants, a page that only a person saw no longer says that the app was told, and an address at another place is told with its warning first.

**Decided here**

- *The owner of an app is told that someone was turned away because it is off or not open to them,* and not who. That they are disabled, or need another way to sign in, is in no organization's log (ADR 0002). An organization that asks for such a reference gets the answer for one that never was.
- *Someone who came through another organization* is named there alone. The app's owner reads what the app sent, and the other organization does not. When a request was wrong before it was settled through which they came, the decision says through which they could: the only one, or the app's own among several. Otherwise nobody is told who it was.
- *A wrong secret belongs to somebody* only when it came with a code or a refresh token of that app. Neither is used up by it.
- *What makes an app less safe or stops it* (no PKCE, a new secret, one more address) says that first, and when it is right. When the app has come for tokens and got them as it is set now, before the request or after it, there is no command at all, only what to look at in the app. An address to return to after signing out keeps its command, with the note that anyone can have sent this: that people get in says nothing of it. Whichever organization somebody came through, the app counts as working, and its owner is told neither who nor through which. When it last did is told of the owner's own people alone: another organization can have a single person, and whoever asks again and again would learn from a time or a day when that person was there. For an address it is said that others get in, that this one is not among the app's, and how to add it if it should be, with the warning, and that all that are there now have to be sent with it. Where somebody else than the app could have written the request, that is said, whoever's browser brought it, with what to try before changing anything. That is so for all that stands in an address, and at the token endpoint until the app has shown its secret.
- *Someone who got in as well* reads that first: "Robin Vega got into Wiki, last at ..., and not with this request."
- *An address is called mended* only when it was stored just as it was sent. Of one with something left out it is said that one like it was added. One with `..` in it, one that the API would refuse and a 51st are never offered as a command.
- *An app that proved its secret* gets codes and refresh tokens that nobody knows written down. In the name of one without a secret anybody can make one up, so those are not.
- *An address at another host, port or scheme* is never offered as a command to run, since whoever answers there could sign in as people.
- *A refusal is told also when it cannot be written down.* The reference then finds the line in the program's own log. A sign-in that works still needs its entry, which is written with the code (ADR 0007), as before.
- *How many entries refusals make* is counted in the memory of each copy, for each organization's log, on top of what 10b built. One network, or one person who is signed in, makes 300 at once and one more each 10 s, and 100 of those about one app. All strangers together make 1000 at once and one more each 5 s, however many networks they have. So one network that sends nonsense about one app hides the faults of no other app, and none that other networks or people who are signed in have with the same one. Someone with many networks can still use up what strangers have in one organization's log. Being turned away from an app counts with it. What is over is counted into `tries_refused`, in the log of the app's owner, or where that is not told, in that of the person's organization. No entry in the first log means none in the second. What ended a sign-in always has its entry, however many faults there were: a refresh token or a code that came twice, and a code that was sent wrongly. There is one of those for each sign-in, and an attack is told by them.
- *A reference can be one of those that were only counted.* The answer for one that is not found says so, with the command that shows the counts. It says it for every reference that is not found, so it does not tell which there are.
- *How to sign in* is said by the rules of now, which can be others than those that somebody was held against. How they signed in before is held against these by the decision's own function, and where it is not known to be enough, what counts now is named and nothing is said to be set up right.
- *The address of a front check* counts as one that the app has, and is never offered for the list, where it is refused (15b). When a front check is gone or has moved to another host, a page that was left open still sends its old address. That is told as what it is, with where the app is now.
- *An app that was removed and added again* is told as that, by the name.
- *A test sign-in is for the app's own organization.* Everyone else gets one answer, whether there is such an app or not.

**Changed outside this ticket's files**

- 10b's: the limit on entries in `store/src/tries.rs`, `strangers.rs` in `store` and `hallkeep` (`/oauth/try`, `/oauth/tried` and the look-up of a code), the words for `tries_refused` in `api/src/log.rs`. The look-up of a code (`codes` in `store/src/oidc.rs`) now says for which app and sign-in it was given.
- `core`: `session.rs` (`Rules::take`), `access.rs` (`SignInTells`, `decide_trying`, `Refused::app_owner`), `audit.rs` (a sign-out of an app names its sign-in too), `oidc.rs`, `signin.rs`, one line in `roles.rs`. `store`: `oidc.rs`, `tokens.rs`, `sessions.rs`, `signin.rs`, `organization.rs`, `audit.rs`, `walls.rs`. `api`: `log.rs`, `fields.rs`. `cli`: `run.rs`, `problem.rs`.
- `signin`: the page of a test sign-in with its template and style. `hallkeep`: `pages.rs`, `tests/oidc.rs`, `tests/ended`, `tests/api.rs`, `tests/parts/mod.rs`, `tests/support/mod.rs` (a connection that is not used is let go of before Hallkeep closes it). `tests/browser/app.spec.ts`, and `console.spec.ts`, where a test ended while the page was still reading. `CONTEXT.md`: explanation, fault, reference.

**Left**

- That an app works is known from its sign-ins, and those go a day after they end. An app that nobody was signed in to for longer has its command again, with the warning.
- One network that sends faults about three apps uses up its 300 entries, and then has none about a fourth. During a flood from many networks, "open the app once more in a minute" gives no entry either to someone who is not signed in.
- Whoever asks again and again whether an app works still sees when the first person of another organization got in after the app was changed, or after nobody was signed in to it for a day, as long as nobody of the owner's own had.
- Right after very many entries were written at once, before Postgres has statistics of them, an explanation can take 0.4 to 0.8 s, or fail with `too_much_to_read`. It goes by itself.
- When a sign-in ended is written a moment after it did, and goes with it after a day. In that moment, and after that day, something that was taken away later can still be given as the cause of an end that no organization's log has, such as signing out of Hallkeep.
- Whoever runs Hallkeep has no command for a reference that is no organization's, nor one that enables a person.
- Whoever's membership ended is to be invited again, with the name of the command and not with one ready to be sent: the explanation does not have their address.
- An admin of an organization that an app was opened to cannot try it.
- A test sign-in does not look at apps behind a front check, nor at `id_token_hint`, nor whether the `client_id` was sent twice. `hallkeep try --sent` says so of both beside the link, and the page does not.
- Access that was lost with a group or a role, or because the app was closed to an organization, is not named as what ended a sign-in: the log does not say whether it was that. It is told as not known.

**Added for the console (22)**

- *Whether an app gets people in* is on `GET .../apps/{app}`, in the list of apps, and in `hallkeep app show` and `app list`: `sign_ins`, with a `state`. It comes from the function that tells an explanation whether an app works, which now takes many apps at once, so the two cannot disagree. Only the organization that the app belongs to is told, and only who may read the audit log. For anybody else, and when it takes too long to find out, it is null and the app is shown all the same.
- *The rule:* the latest that counts says it, and what counts is only what no stranger can cause.

  | What happened | What it says |
  |---|---|
  | The app was given the tokens of a sign-in, or its front check let somebody in | It gets people in |
  | It came with somebody's code and a wrong secret, a wrong address or PKCE that did not fit | It does not, at the first one |
  | It never came for a code, came too late, or came twice with the same | Nothing once: that is a closed tab, or a page that was loaded again. After three sign-ins of that kind, one after the other, it is `not_known` whether the app still works. An app that nobody ever got into has `stopped` with it |
  | The person signed out meanwhile, or the code was another app's | Nothing |
  | A wrong request, with or without somebody signed in, or somebody who was given no access | Nothing against an app that ever worked. Of a request the reference is told beside the state |

  | `state` | What it says |
  |---|---|
  | `never_tried` | Nobody has come to it |
  | `works` | The latest that counts got in. `last_at` is when, for the organization's own people. When only people of other organizations got in it is null, as above |
  | `stopped` | The latest that counts did not get in, with `stopped_since` and the `reference` of the last. Where nobody ever got in, everything that went wrong counts |
  | `not_known` | Nothing that counts is known since the app was set in another way, or any more, or nothing came of the last three sign-ins |

- *Why it is not known* is `why`, because one reason is usual and another wants a look. `changed`: nobody of the organization got in since the app was set in another way, with `why_since` for when that was. `unfinished`: nothing came of the last sign-ins, with how many (`unfinished`) and since when. `long_ago`: somebody may have got in since, and nothing that is kept says it. It is null for an app that somebody is on their way into for the first time. `changed` is said only when all that was tried since can be seen. An app that is open to other organizations can have let in their people meanwhile; that is not told, so the words are about the organization's own.
- *Whether anybody ever got in* is `ever_worked`, beside each state. With `stopped` it tells an app that was never set up right from one that worked, and with `not_known` one that nobody opened lately from one that nobody ever got into. It is kept in a table of its own (`apps_that_worked`, migration 0021), because sign-ins go a day after they end and the log is cut. It is written after whoever got in was answered, the first time ever and the first time after the app failed. It says nothing of when. An app from before counts from its next sign-in, or at once when it has an open one.
- *That an app fails* is kept there too (`went_wrong_at`), and the next sign-in that goes well takes it away. The log alone would say "stopped" of an app that failed once and worked for days after, as soon as those sign-ins are gone.
- *A change* is only one that signing in rests on: turned on or off, the redirect addresses, the secret, PKCE, the front check and its key, and to whom the app is open. Its title, name and picture are none. When that was is kept with each row that is changed (`set_at`), so nobody who changes one waits for somebody who changes another, and it does not hang on how much else is in the log.
- *Three sign-ins that the app never came for* are something that somebody else can cause: whoever has a page can send visitors who are signed in to the app's own address, with a `state` that the app refuses. So the state is then `not_known` and never `stopped`, and an explanation still offers no command that makes the app less safe. Only a failure with a real code does that. Until now an app that worked got no such command at all, also when its secret had become wrong.
- *Who can still cause `stopped`:* whoever may open an app, with a code of their own and a made-up secret; and for an app that does not check `state`, whoever sends somebody to it with a code of their own. Both last until the next sign-in that goes well, and an explanation names the fault.
- *What a stranger sends takes the place of nothing that counts:* the last 30 tries that say something of an app are looked for by themselves. All of it is among the newest 1000 entries about the app. Behind more than those, `stopped` still holds and loses its reference, and `unfinished` is not seen any more.
- *Whether an address is a verified one* is on `GET /me`, for each organization of the caller: `address_is_verified`, asked of the address that this organization shows of them, as apps are told it (13). It is null for an agent.
- *Left:* that nobody came for a code is known for a day. After that nothing tells such a sign-in from one that went well and ended. So an app that nobody ever got into is `not_known` then and no longer `stopped`, and one with an older sign-in that is still open says `works` again, until somebody tries it. An app that only ever failed is `never_tried` again when the log is cut. What an app does with a refresh token does not count.
- *Measured* once, in a debug build, in a Postgres of its own with 500 apps, 1,000,000 entries about them and 50,000 open sign-ins, at a load of about 25: one app took 10 to 24 ms, 200 apps, which are a full page, 49 to 67 ms, and all 500 at once 0.11 to 0.13 s. The migration took 0.36 s.
