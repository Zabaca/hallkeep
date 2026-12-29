# 7. An installation has one issuer, and one function decides every access

Status: accepted, 2026-12-23

## Context

Nine login servers published 309 security advisories in three years. The largest groups are a check missing on one of several paths, something from one organization accepted in another, and links built from an address the visitor sent. See [the research](../research/architecture-from-rivals.md).

## Decision

- **The issuer and the passkey domain are stored, permanent and never read from a request.** They are set once, at setup. Apps and passkeys are tied to them, so changing them later breaks both, and setup says so. Every link Hallkeep makes is built from the stored issuer.
- **`decide_access` in `core` is the only way in.** Every sign-in to an app, code exchange, token refresh, front check and SAML response calls it, and only its answer can be turned into something an app accepts. The types enforce this: what issues a token takes the decision as an argument, and nothing else can construct one.
- **A session records what was proven, how, when and for which organization.** An organization's rules are checked against those proofs when an app is opened, and the person is asked only for what is missing. An organization's outside login proves nothing for another organization, and is not enough to change the person's own sign-in methods.
- **Signed access tokens live for five minutes.** That is how long an app that checks tokens by itself can go on accepting someone who was offboarded.
- **Private keys and other secrets are encrypted** with a key ring kept outside the database, each value bound to its purpose and row. Without the ring the program refuses to start.
- **Lockout and access are never cached.**
- **State is plain tables, with an insert-only audit log written in the same transaction as the change.** No event sourcing: the server known for it is leaving it.

## Consequences

- An access check costs a database read, on front checks one for each request. This is measured before anyone optimizes it.
- A second address (an organization's own domain) is a new issuer row, and existing apps keep theirs.
- Losing the key ring means issuing new keys and re-entering secrets, so the setup has to say to keep it.

## Amended 2026-12-24: how the decision is asked, and what counts for whom

- **The decision reads its own rows.** `decide_access` takes ids and asks the store for everything, from one moment, each time. A caller cannot hand in what it read earlier and cannot skip a check. The store reports what it found and judges nothing. Only `store` may implement what the decision reads through, and a test holds that.
- **What an app was given earlier is asked about with `decide_again`:** a code, an access token, a refresh token. It reads the person, the membership, the access and the app like `decide_access`, and takes what was proven from the sign-in to the app, which keeps when and how the person signed in. The browser's session may be gone by then, when the app is set to outlast it. The organization's longest time for a sign-in counts all the same. How long someone has been away cannot be told from an app that renews on its own, so that limit does not count here. It does behind a front check (amended 2026-12-25, below).
- **Only the latest way in counts.** When what was proven satisfies the rules in several ways, the sign-in to the app keeps the latest of them, and nothing older than it. So one time is true of all that is kept, and a new proof makes no old one younger.
- **Three more doors work the same way:** `decide_inside` for a person in an organization's console or API, `decide_key` for an agent, and `decide_fully_signed_in` for a person who changes how they sign in. What they may do is a closed list of permissions, and each role is a set of them.
- **Time limits belong to the organization too.** Each has its own for how long a sign-in counts and how long someone may be away. A session therefore remembers its longest time away, and each proof takes that along into the session that replaces it. Otherwise coming back to a patient organization, or proving something to it, would make a stale session fresh for a strict one.
- **Someone with access through two organizations is asked which one,** also when only one of them would let them in without another proof. What is asked does not depend on what happens to be proven.
- **That a session is over comes before every other reason,** so an old cookie learns nothing about its person.
- **An outside login tells its organization nothing of the others.** Whoever runs it can sign in as anyone it has. In a session that holds no other sign-in, every other organization gets one answer, "sign in another way", which names nothing and goes into no organization's log, whether or not the person belongs there. It is no choice either, and its rules do not lengthen the session.
- **Changing how someone signs in takes a whole sign-in of their own:** what they proved by means of their own has to be enough for each of their organizations that accepts any such means, and for the usual rules when none does. So a password without its second step is not enough, and one organization's lighter rules open no way into another. The usual rule stands in for one that nobody can meet, and where it cannot be known which sign-in an organization wants, it takes a passkey. An invitation or a recovery, for someone who has nothing yet, checks its own proof instead.
- **Rules that cannot be read shut the organization whose rules they are,** and none of its people's others.
- **An organization does not see a person's sign-ins to Hallkeep,** only its apps and console being opened. The first would show it when its people are busy elsewhere. An operator can see them.
- **Whoever acts is looked at again when they change something,** in the transaction of the change: the organization, their membership and role, and that their session or key has not ended and they are not disabled. For a change to who holds which role, other such changes in the organization are held back meanwhile. So two owners cannot remove each other at once. A disabled owner does not count as the one who stays, so an owner who is refused can work out that another is disabled.

## Amended 2026-12-24: what is remembered of limits on tries

"Lockout and access are never cached" holds for access without exception. Of the limits on tries (ticket 10b) each copy of the program remembers one thing, because asking the database about each of a million refusals would be the way to make Hallkeep slow:

- **That something has to wait,** for ten seconds at most. So someone whom another copy has let off meanwhile can be told to wait for up to ten seconds more. That something may be tried is asked of the database each time.
- **A secret that Hallkeep made is not among it:** a key, the secret of an app, the key of a proxy. Nobody guesses one, so it is looked at first, each time, and only a wrong one is counted (amended 2026-12-25). So a right one is never held back by what others send from the same address.

## Amended 2026-12-25: an app is told through which organization someone came

- **Every app is told, without asking:** the claim `organization`, with the `id` and the `name` (the short name) of the organization that the access was decided in. An app that is open to several could otherwise show the people of one what is another's, and one that is open to a single one today can be opened to more tomorrow. So it hangs on no scope, and not on `groups`: groups are left out for people of another organization than the app's own, which are the very people an app has to tell apart by this.
- **It comes from the decision and from nowhere else,** so it is never one that the person merely belongs to. It stays the same through every refresh, because a sign-in to an app is for one organization. When access through that one ends, the refresh is refused, also for someone who could open the app through another.

## Amended 2026-12-29: the title too, and an API is told without asking

- **The claim has the `title` as well,** in the ID token, at userinfo and in what the front check tells, on the same terms as the short name. That of a customer is `customer-` and twelve digits, which an app can show to nobody. The title is free text that the organization writes, two can have the same, and it changes: an app shows it as text and knows nobody and nothing by it.
- **An access token and the answer about a token (introspection) name the organization by its id alone:** `"organization": { "id": "..." }`. An API that checks tokens by itself could not tell the people of two organizations apart, and one that would have to ask userinfo each time leaves it out. The id can stand in a token for five minutes because it never changes for a sign-in. Roles, groups and what the organization is called do change, so they are at userinfo and not here.
- **A token from before this has none.** An API that needs the organization refuses such a token; it is over in five minutes. The answer about it does say the organization, since that comes from the decision and not from the token. While copies of the version before run beside new ones, one of those can answer without it: an API that needs it then asks again, and does not refuse.

## Amended 2026-12-28: an app can name the organization

- **The parameter `organization` of an authorization request is the id that the claim `organization` says.** The decision is asked about that one alone, so nobody chooses, also with `prompt=none`, and what stands in the address of a page of ours does not take its place. An app that wants somebody new to sign up leaves it out, or names the organization that people come into. It gives nothing: whoever may not come through it is refused as at any other time.
- **What an app names is told no more of than any other refusal.** Not theirs, none, without the app and left answer alike, and the same is written for each, so that the time says no more than the answer. With `prompt=none`, an organization that somebody left does not have their turning up with it in its log; by the page it does, as before.
- **Asking for access from such a refusal asks that organization,** and that the app is open to them through another is no yes to it. What is asked of each organization by name has its own answer and its own wait after a no.
- **What somebody last came through is put first where they are asked,** and never taken without a word. It is a row of theirs that no organization reads, and nothing is decided by it.

## Amended 2026-12-24: what signing out ends

- **Signing out of Hallkeep ends the sign-ins to apps that were begun from that session,** with their codes and refresh tokens. An app can be set to outlast it (`outlasts_sign_out`), for one that works while nobody is there. Its refresh token then goes on, and it is told of the sign-out all the same. An access token that an app checks by itself still lives out its five minutes.
- **`outlasts_sign_out` is about signing out and nothing else.** Someone who comes back by a recovery and has what they had before removed says that somebody else may have had it. That ends every sign-in to an app, also those that would outlast signing out, and every key for an agent that goes back to them: whoever was signed in as an admin can have made one, and others with it. Each organization has that in its log. When they keep it, all of those go on. The page names the keys before they choose, since agents may depend on them.
- **Signing in again is not signing out.** The session that takes the place of another takes its sign-ins to apps along, unless someone else signed in.
- **It ends them also when the session is long over by its time,** as after days away in which the apps went on by themselves. So a session is kept for as long as such a sign-in hangs on it, and is worth nothing else. The page then names nobody. Once the browser has dropped its cookie nothing ties it to them any more.
- **An end is written by the database,** wherever a sign-in to an app is marked as ended: what was given for it ends with it, and the job that tells the app is queued in the same transaction. So no way to end something can forget either.
- **Access taken away ends the sign-in to the app.** Giving it back later does not bring that sign-in back. Changed rules end nothing by themselves: the next refresh asks, and is refused.

## Amended 2026-12-25: a sign-in to an app rests on an admission

- **Someone can begin sign-ins without number, and whoever takes their access away may not wait for that.** So one row for a member and an app, the **admission**, says that they were let in. It is made at their first sign-in there and ended when they lose access, and every sign-in names the one it rests on.
- **What a change costs depends on whom it touches, and not on how large the organization is.** So each change that can take access away says what it takes: a grant, a group, a member's place in one, a role of an app. The database ends the admissions that rested on that and on nothing else. The type that such a change works with asks for it, so that none can be written that forgets.
- **What concerns everybody at an app is one row.** An admission rests on a **ground**, which the app and its being open to the organization make together. When the app is turned off, removed or closed to the organization, that ground is gone, and every admission on it is worth nothing at that moment. An app that is turned on again, or opened again, has a new ground.
- **A sign-in whose admission is gone is over at once,** whatever its own row says. With access given back, the next sign-in makes another admission, so what was over stays over. Whoever reads a sign-in asks `sign_in_is_over` or `decide_again`, never `ended_at` alone.
- **Whoever begins a sign-in and whoever takes access away hold the same lock,** so that one of them sees what the other did. It is the lock of the one grant, role, group or place in a group, so nobody else who opens an app waits.
- **The ends are written down after the answer,** by a job from the same transaction, 500 at a time. The apps are told from there.
- **A session has at most 500 open sign-ins to one app, and 50 more that the app never took up,** because it did not exchange the code. The oldest of the same kind gives way. Any page can have a browser begin sign-ins that nobody finishes, and those may not cost anybody the one they work with.

## Amended 2026-12-25: how an app is told

- **An app that answers is there, whatever it says.** What it refuses is asked again about a minute, an hour, six hours and a day later and then given up, and holds up nothing else: what refuses can be a proxy in front of an app that is away. Only silence (no connection, no answer in time, or an answer that says that something is wrong with the app or that it is asked too much) has all that goes there wait, a quarter of an hour at most. What was never tried goes first, and waits a minute at most.
- **Nothing is given up before it was tried.** What an app was silent about is given up after a day.
- **An app is told where it wants to be told by then,** and not where it was when the sign-in ended. When the app is gone, it is told at the last address it had.
- **What nobody ended is removed too:** once a sign-in can lead to nothing any more, upkeep takes it away, in portions.

## Amended 2026-12-25: being away, behind a front check

- **A front check asks with `decide_while_there`, and gets the answer that Hallkeep itself would give.** Every request is seen there, so how long someone was away can be told. It is `decide_again`, and beside that what the person has proven in their session at Hallkeep is held against the same rules, as when they open the app from there. So nobody goes on in an app whom Hallkeep would ask to sign in, and nobody is sent to sign in who is sent straight back.
- **The rules are those of the one organization that the person came through,** as everywhere, and not also those of the organization that owns the app. Hallkeep would let the person in again by the first alone, so a stricter answer here would send them round in a circle.
- **Being there counts for the organization through which somebody came, and for no other.** A page of Hallkeep itself counts for all of them. Another organization's proxy has the cookie of its own app and can go on asking with it when the browser is long closed, so if that counted everywhere, one organization could suspend the limit of another. Whoever works all morning in one organization's app therefore signs in again for a stricter other one. The longest time away is kept for each organization too, so nothing makes a session good again that its rules have ended. When something more is proven, each older proof takes along to the new session what each organization saw.
- **Only what is let through counts.** A request that is refused, for whatever reason, is no sign of anyone.
- **It is noted about once a minute, so the limit is kept to within a minute, on the strict side.** Someone can seem to have been away for up to a minute longer than they were, and never for less. With a limit under two minutes it is noted twice in that time. Of all requests at one moment, over all copies of the program, one writes, for each session and organization. It is noted after the answer, which waits for nothing but the decision. What waits to be noted is bounded, and is lost when the program stops. One note of a person is under way at a time, and when there is no room, whoever has the most waiting loses their own, so nobody is asked to sign in again for what another person does. A session that something else holds is skipped. In each of these cases the next request notes it, and if there is none in time, the person has to sign in earlier.
- **A page that asks by itself keeps its person there, in the organization whose app it is.** No server can tell a tab that is left open and asks every minute from someone who reads, and guessing by addresses or headers would throw out people at work. So the idle limit ends the sessions of those whose pages are quiet, and `longest_hours` is what ends all others. Whoever sets the limit is told so there. An open WebSocket is one request, when it opens, and does not count after that.

## Amended 2026-12-28: a proof goes with its outside login

- **What an outside login proved names the login and its edition,** which is the login as it was set up at that moment. The database gives a login another edition at every change, and none ever comes back: not when the change is undone, not when a login that was off is turned on, and not for one that is made again with the same id. A proof counts only while its login is there, on, and of that edition. So nobody has to go through the sessions of the people who came by a login that is not trusted any more.
- **It ends at once, also in what is open.** A session with nothing else in it holds no sign-in any more: at the next look the person is asked to sign in, and what they showed of their own stays when there is any. An app is refused at its next refresh or front check, as with changed rules. An app that checks tokens by itself goes on until the token it has runs out, which is minutes. The app is not told, because the sign-in to it is not ended but worth nothing.
- **What was done meanwhile stays, and that has to be looked at.** An admin who came by that login alone is asked to sign in, and an agent that they let in goes on for its 30 days, as does a key that they made, because both rest on the membership and not on the session. A key keeps which logins stood in the session that it was made in, or that said yes to it. Turning a login off is to show those keys, and end the ones that are chosen (ticket 44).
- **A change counts unless the database is told that it does not.** A column that a later migration adds to a login makes another edition when it changes, until somebody puts it on the one list of what is harmless. Its title is on it. Its secret is no column of the login but has a table of its own: the server behind it is the same one with a new secret, changing that once a year must not sign a company out, and nobody can show it by reading a login.
- **The login's row is its organization's alone.** Its people see only that an edition stands. Off, changed, gone and never there are one and the same to them, and to everybody else there is nothing to see.
- **One kind of login may count for somebody else's organization:** one at a server whose address stands in the program, that an organization opened to the customers of its app and one of them took. In `core` it is a type of its own, without a value until there is a way to take one, and it names its server from a list. A login with an address that somebody typed fits into it nowhere, and the database lets a proof count for no organization but the login's own.
