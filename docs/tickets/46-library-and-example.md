# 46. A library for apps, and an example

**Outcome:** a developer, or their agent, adds sign-in with organizations to a TypeScript app in one sitting.

**Read:** results of 06, 11, 41, 42.

**Owns:** `packages/js`, `examples/app`.

## Build

- **A small library** over a well-known OpenID Connect one, not a new protocol: sign in, sign out, who is this, which organization, does this role apply, refresh, and checking a token in an API. For servers first (Node, Bun, Workers), a thin part for React. Tokens stay on the server and the browser has a cookie.
- **The example app:** a small tool with two customers, roles, inviting a colleague, the customer's own admin pages, signing out everywhere. Up with one command, and it is what the browser tests run against.
- **A page for developers** and one for their agents, tested: a fresh agent adds sign-in to an app that has none, with only the docs, and the transcript is in the Result.
- Not published to npm: that is the owner's to say.

## Done when

The example's browser tests pass in CI, a sign-out in Hallkeep ends the example's session, and the fresh agent finished without help.

## Result of 46a

The library, over what 11 has. The React part, the example app, the pages for developers and agents, roles and organizations are 46b.

- **Built on** openid-client 6.9.1 and jose 6.3.1, both MIT, both by one author (Filip Skokan), with npm's record of the build. openid-client is certified by the OpenID Foundation as a relying party. They run on Node, Bun and Workers with nothing native. Versions are exact in `package.json` and `bun.lock`; nothing in this repository asks for newer ones by itself.
- **Two things openid-client leaves to its caller,** which the library does: it compares issuers as addresses, so the library holds the named text against what Hallkeep says; and it checks an ID token's signature only when told to.
- **The sign-in is kept on the app's server,** in a store that the app gives. The browser has a sealed id. The store must read what it last wrote, so Workers KV will not do: the library has a Durable Object for Workers.
- **Two refreshes at once** send one request from one process on Node and Bun. Across processes, and on Workers, where one request cannot wait for what another began, Hallkeep's same answer within 30 seconds (11) keeps them signed in.
- **What openid-client keeps on an error** can hold the tokens that it read, so the library passes on its words alone.
- **Offline access is required** of the app: without it the library says how to turn it on.
- **An API checks a token by itself,** so one of an ended sign-in works until it ends, five minutes at most.
- `private` in `package.json`: not published.

## For 46b, from the reading of 46a (PR 139)

- Keys that cannot be read when a logout letter comes: 503 and not 400, so that Hallkeep tries again.
- A `return_to` of 3,000 letters makes a cookie over 4,096 bytes, which browsers drop.
- What passes without a word and should not: 43 times one letter as the secret, `path: "login"`, a whole address in `afterSignOut`, a store without `delete`, a store that reads late.
- Problems of the settings are shown to the visitor and logged nowhere; it should be the other way round.
- In the README somebody had to guess: that the command needs a server and a key, what stands for `Bun.escapeHTML` and `Bun.serve` on Node, whose `clientId` an API gives, how secrets reach a Worker.
- Not tried: Cloudflare itself, real Safari, Windows, a change of keys, two real processes.

## 46b on paper (2026-12-28), agreed

By reading main at 9967b5ab; nothing is built or tried. Where this differs from "Build" above, this is newer.

**One idea carries it:** a sign-in is somebody *at one customer*. So the organization and the roles stand on the session and not on the person, and an app can ask for a session at the customer that its page is about.

### The cut

Lines are guesses, without tests.

| | What | Lines | Waits for |
|---|---|---|---|
| **46b-1** | **The library:** `session.organization` and `session.roles`, `hasRole`, the session at a named customer, switching, signing up (`prompt=create`), who a token is for in an API, and the five things that the reading of 46a left (above). The README says `organization` (`later.md`, PR 186). Good by itself, for any app that is open to several | 700 | nothing |
| **46b-2** | **The example app,** `examples/app`, up with one command that builds on `scripts/demo`, and its browser tests in `scripts/test-js`. Its two organizations are made with `hallkeep organization create` and an offer | 800 | 1. Once 42c is on main they are made as customers, a small change |
| **46b-3** | **React:** a provider, `useSession`, buttons to sign in, out and switch, and one page of the example that uses them | 350 | 1, 2 |
| **46b-4** | **The page for developers and the one for their agents,** and the trial with a fresh agent, which the lead starts | 500 | 1, 2 |
| **46b-5** | **Customers without the maker:** inviting a colleague from the example, the link into their own admin pages, signing up as a customer of one's own | 400 | 42d for the invitation, 42f for the link, 41's part 4 for the last. Each goes in when its own is there |

42e and 44 hold nothing up: the app's own server makes customers in no part of this, and how somebody signs in is not the app's to know.

### What an app can do wrong, and what makes it hard

| Wrong | What the library does | What it cannot do |
|---|---|---|
| **Data kept by the person alone.** `sub` is the same at every customer of a maker, so Ana's notes at Lakeside Bakery would show at Harbor Books | `session.organization` is always there; an answer without it is refused. It is taken off `person`, whose comment says today to keep `sub` "and nothing else" | See the app's queries. The example's store takes the organization first in every function, and 46b-4's trial looks for this |
| **Signed in for another organization than the app asked for** | The one asked for is sealed with `state` and held against the ID token. At each refresh the ID token and userinfo have to name the one that the sign-in began with, or it ends | |
| **Two tabs, two customers.** There is one sign-in in a browser: switching in one tab makes the other tab's form write into the wrong customer | `session(request, { organization })` answers only at that one, and otherwise throws `organization` (409), whose page offers to switch | Notice it when the app's address or form names no customer. In the example every address does: `/o/<id>/...` |
| **A link that switches somebody without a word** | Switching is a `POST` from the app's own page, held as signing out is. A link to sign in at another customer than the present one shows a page with that button | |
| **A sign-in left behind after switching** | The earlier one is given back to Hallkeep (`/oauth/revoke` ends it), not only forgotten | |
| **A role that was taken away since** | Roles come from userinfo at each refresh, so none is older than five minutes; when Hallkeep does not answer it is 503, never the old roles. `refresh(request)` asks now, for what cannot be undone. Who loses the app altogether is out as soon as Hallkeep's letter comes | Know of a role that the app wrote down for itself |
| **A role that means nothing, or another's** | The app names its roles once, and any other is an error, in the types and when it runs. No role is none: there is no usual one. Groups are not given, since a customer names its own groups and could name one `admins` | |
| **A token meant for another app, or for another customer** | `check` refuses the first already (R50) and gives no organization, since the token has none. `who(request, { organization })` asks userinfo after `check` and gives organization and roles as they are now | Stop an API that believes a header beside the token. The page for agents says so |
| **Tokens or another's page in the browser** | The access token is left out when a session is spread or written as JSON, and the provider takes only `forBrowser(session)`. On coming back to a tab the provider asks who is there and covers a page of another customer. Roles there are for what is shown, never for what is allowed | Keep a cache in front of the app from giving one customer's page to another |

Each row of the middle column gets a test that goes red without it, and the refusals among them go into R50.

### What the example shows

**Notes,** from Northwind Dental, whose owner is Robin Vega. Two customers: Lakeside Bakery and Harbor Books. Ana Duarte is at both, `editor` at the first and `reader` at the second; one more person is at each. Roles: `editor` writes and removes notes, `reader` reads.

Signing in and being asked which customer; the notes of one and never the other's; Ana without the button at Harbor Books, and refused when she sends the form all the same; switching, with the old tab turned away; a role taken away and gone after a refresh; an API of its own; signing out in Hallkeep and being out of Notes. It is written without React, so that it shows what a server needs; one page has it with 46b-3.

### Missing in the API, named and not built

1. **An app is told the short name of an organization and not its title.** That of a customer is `customer-` and twelve digits, which nobody can be shown. 42d's `GET .../{customer}` gives the title, with a key; a `title` in the claim would do for every app. Until then the example keeps titles of its own.
2. **An access token names no organization,** and the answer about a token (introspection) does not either. So an API with several customers asks userinfo at each request. The id in the access token would save that, though not for roles.
3. **No app is told when a role changes and the access stays,** so it is up to five minutes late unless the app asks.

**Left out:** Hallkeep's API in the library (the example sends its one request itself), several sign-ins at once in one browser, apps without a secret, React for apps without a server.

**Not known:** how much asking userinfo at each request of an API costs; whether 409 for the other tab is understood by whoever builds an app, which the trial will show.

**Decided by the lead (2026-12-29):** the cut stands, and 46b-1 is read by two. Of what is missing in the API, 1 and 2 are built first, by themselves (below). 3 stays: a row in `later.md`, and a sentence in the page for developers. That page also says that a title is shown as text, and that nobody and nothing is known by it.

## Result: what an app and an API are told of the organization (2026-12-29)

- **The claim `organization` has the `title`** beside the id and the short name: in the ID token, at userinfo, and in the token that a front check gives. A front check has no header for it.
- **An access token and the answer about a token (introspection) have `"organization": { "id": "..." }`,** and neither the roles nor what the organization is called, which can change (ADR 0007). So `check` in the library can give the organization, and `who` is for roles.
- **A token from before has none.** Hallkeep itself never reads it there, so such a token goes on working, at a copy of either version. The answer about it names the organization all the same, since that comes from the decision.
- **The OpenID Foundation's suite** finds nothing new: 84 modules, all as `conformance/expected.json` says, which did not change. It looks at which claims the ID token and userinfo have, and not into the access token.

## Result of 46b-1 (2026-12-29)

**The library knows customers.** `session.organization`, `session.roles` and `session.hasRole`, `session(request, { organization })`, going over to another organization, signing up, and in an API `check` with the organization and `who` with the roles as they are now. The comment on `sub` says that it is the same at every organization, and the README begins its part on customers with that.

**Decided while building**

- **The organization is asked for in `session` itself,** and the answer to another one is an error and not null: null would send somebody to sign in who is signed in. `problem(error, request)` makes the page, with the button to go over.
- **Going over is `POST /auth/switch`,** held as signing out is. Where they are now stays until they are back, and then that sign-in is given back to Hallkeep.
- **A link that names an organization** signs in whoever is not signed in, and shows somebody who is at another one the page with the button.
- **The app names its roles** (`roles: ["editor"]`), which makes a wrong one an error in the types and when it runs. One that Hallkeep tells and the app does not name is left out without a word: it may be newer than the app.
- **The access token cannot be seen when a session is copied,** so it does not end up in a page by mistake.
- **`check` asks nobody and `who` asks userinfo.** A token that names no organization is refused, so the library needs a Hallkeep with the change above.

**What the reading of 46a left** is done: 503 when the keys cannot be read, so that Hallkeep tells of the sign-out again; a path to come back to of 2,000 letters at most; a secret with fewer than 16 different bytes, a `path` or `afterSignOut` that is no path of the app and a store without `delete` are refused at the start; a store that is behind is told of at the sign-in and at a refresh, as far as one process can see it; faults of the settings go to the log and not to the visitor; and what somebody had to guess in the README.

**Found on the way:** a refresh wrote back a token that was used up when another process of the app had refreshed meanwhile, between the token and userinfo. Half a minute later that would have signed the person out. It keeps what the other one wrote.

**Weak**

- An app that names no organization in its addresses gets no help from this: `session(request)` alone says who is there now.
- A store can be behind only for other copies of the app, as Workers KV is. One process does not see that.
- Whoever goes over loses what they typed in the form that was turned away, but for the browser's way back.

### The reading of 46b-1 (2026-12-29)

Two readers: one tried to mix customers up, with an app written by the README alone; the other looked at refreshes, the store and what fails.

- **A role that was taken away went on while userinfo failed,** five minutes at a time: the new token was kept with the old roles before Hallkeep had said who they are now. It is kept as half known, and until the other half is there every request asks, and nobody gets the old roles.
- **A used token was still put back,** at the first of the two writes, when another process had gone on meanwhile. Both writes look first, and so does a second try after a lost answer.
- **`{ organization: undefined }` turned the guard off without a word.** It is an error now, in `session`, `refresh`, `check` and `who`.
- **A path to come back to** is measured as it is kept: 2,000 backslashes made a cookie that browsers drop.
- The page for somebody at another organization says where its button leads. The README says that a thing is looked for by its id and the organization's together, that a page's script needs the organization in its addresses too, and how an app keeps a sister host out of its own forms.

**Left open, decided by the lead:** a question that reaches Hallkeep late, after another process has gone on twice, ends the sign-in, since the store has no lock. The README says to call `refresh` before what cannot be undone and not for every request.

## Result of 46b-2 (2026-12-29)

**`examples/app/try` starts Notes,** on the Hallkeep of `scripts/demo`, with Lakeside Bakery and Harbor Books in it, and prints a link for each person. It shows what is listed above under "What the example shows", and its README has five things to try and a table of what to take from it. One test in a browser goes through all of it with the real program (`tests/browser/library/notes.spec.ts`, in `scripts/test-js`). It fills Hallkeep with the script that `try` uses, so that this cannot break unseen.

**Decided while building**

- **One role, `editor`,** and not two as in the paper: whoever has the app without it reads. A second role would have asked for a page for somebody with neither.
- **The role goes by a group, Editors.** Then a customer's owner gives and takes it in the console, by putting somebody into the group.
- **Removing a note asks Hallkeep first** (`refresh`), since it cannot be undone. Writing one goes by the session, which can be five minutes old.
- **Notes is at `127.0.0.1` and Hallkeep at `localhost`,** because a browser keeps cookies by the name and not by the port.
- `scripts/demo` lets Hallkeep reach `127.0.0.0/8`, or it could not tell Notes that somebody signed out. Its browser is in a file of its own now, for both scripts that fill one.

**Missing, named and not built**

1. **A customer's owner does not see an app that was opened to them in their console:** "No apps yet". `GET .../apps` lists only those that belong to the organization. So who may open it is said with `hallkeep access` or the API alone, and the owner has to be told of the app's id.
2. **The console lets somebody in to an app without asking for a role,** also where the app has roles.

**Added after it, with a Hallkeep that struggles:** the test takes a role away while Hallkeep gives new tokens and does not say who somebody is. Nothing is removed, no page has the old role, and once Hallkeep is well the page has no form. This found that Notes told whoever had lost it altogether that they read; they are asked to sign in now.

**Weak:** the notes and the sign-ins are in memory, so the example shows no database. The words and the comments say what a table needs.

**The reading of 46b-2:** Ctrl-C ended Hallkeep with Notes when `try` had started both, and all that was made was lost: `scripts/demo` starts it in a process group of its own now. Notes no longer shows whoever asks the words of an error, and answers 400 to a form that it cannot read. The README's fourth step begins at the bakery and says what June chooses.

## Result of 46b-3 (2026-12-29)

**`@hallkeep/js/react`:** `HallkeepProvider`, `useSession`, `SignIn`, `SwitchOrganization` and `SignOut`, and on the server `hallkeep.forBrowser(session)` with the route `/auth/me`, which answers the same. One page of Notes uses them: it searches the notes in the browser.

- **`forBrowser` takes each part by its name,** so a token does not go along, not even one that somebody put into the session by hand.
- **Coming back to a tab asks who is there** (focus, the tab being seen again, the browser's way back). Somebody else, or the same person at another organization, covers the page. Of the same person it is only hidden, so what they typed is there again; of anybody else nothing is left in the page.
- **When the app does not answer, the page stays.** That says nothing about who is there, and the server refuses what is wrong.
- **A role that the app does not name is an error** in the page too.
- React is an optional peer, so an app without it installs nothing more. A test holds that nothing of the server gets into a page.

**After its first reading:** the way back in the browser asks too when the page is read again from what the browser kept, which Chromium and Firefox do and call nothing "kept whole"; the README sends such pages with `no-store`. The newest question counts while an older one hangs, an answer that is not the app's covers nothing, and the cover has a heading that takes the focus. The README says that the cover hides and stops nothing.

**Weak:** a page that nobody leaves and comes back to is not asked about, so it shows the earlier role until then. Two windows side by side are asked about when one of them is pressed.

**Three rows of the reading of 46b-2 are done with it:** a file sent as a note is refused, HEAD answers as GET does, each "Remove" says which note, every page has a heading and a `main` (the library's `problem` page too), a test holds that an address of one customer leads back to that one, and `try` says in a sentence when a port is taken or when it was stopped while it filled, and keeps to the address that Hallkeep knows.

## Result of 46b-4, before the trial (2026-12-29)

**Two pages:** [`docs/apps/README.md`](../apps/README.md) for whoever builds an app (what to decide, what the app does, what it cannot count on, another customer, before it is for real, when it does not work, without the library), and [`docs/apps/agents.md`](../apps/agents.md) for an agent (what to find out, the commands, the order of the changes, what never to do, what to test, what to report). The reference stays in the library's README, which has Express now.

**The page for agents was followed once by its writer,** on a small Express app with SQLite, without sign-in and with data in it, against `scripts/demo` with an agent's key: tests as the page asks, the types, the three `curl` lines, and a sign-in, a change and a sign-out in a browser. That is no trial, since the writer knows the library.

**Found by it, and mended:** on Express the library took the body away from the app. `toRequest` began to read as soon as it was called, so the app's own parser got an empty form, or waited for ever for a longer one. It reads now when somebody asks.

**From `later.md`:** the page names the parameter `organization` (PR 186) and says that a changed role is up to five minutes late.

**Not in the pages:** Next.js, Fastify and others by name, since none was tried. The README says what holds for each: one that has the web's `Request` gives it as it is.

### The trial (2026-12-29)

**A fresh agent added sign-in in 28 minutes, with the agents' page alone,** to the same small Express app, for several customers. 7 of the minutes it waited for a yes. Two organizations were kept apart by id and by address, whoever had no role changed nothing, and somebody whose access was taken was out after 1.5 seconds. It did not show one person at two organizations, nor going over from one to the other; the next trial does.

**What it met, and what the reading found, is mended:**

- **On Express 4 an address of another organization ended the app for everybody,** since nothing there catches what an async function throws. The README's part has `caught`, is strict TypeScript, and is run by a test on Express 4.22 and 5.3.
- **`cache-control: no-store` was asked for under React alone.** It is a step and a test now, and stands in the README's first example.
- **No test noticed a delete that takes `session` in place of `refresh`.** The stand-in says both what the roles were and what they are now, and the list has the test.
- **The stand-in** answers without an organization too, and `hallkeep` is made by a function, so tests need no settings.
- **One rule for a form of another host** in the README, the page and the example: `Sec-Fetch-Site`, and `Origin` where it is missing.
- **Another customer** is `hallkeep app customers add` (42c). An agent waits for a person there and at both ends of an offer, and goes on meanwhile.
- **`scripts/demo customer APP`** opens an app to a second organization and prints links for its owner and for Ana Duarte, who is at both. The page has a script with a virtual passkey that comes in by them.
- Smaller: types that nothing checks, `node --env-file`, a `.env` that does not end its last line.

### The second trial (2026-12-29)

**A second fresh agent needed 27 minutes** with the mended page, kept two companies apart in Chromium with one person at both, and left no gap open in its app. Mended after it and after the second reading:

- **`no-store` does not do what the pages said.** Measured with Chromium 161: when somebody signs out in Hallkeep, no cookie of the app changes, and Back shows their page as it was. Firefox 162 and WebKit 27.2 ask again. `examples/app/back.js` asks again in all three, the README has the same lines (a test holds them together), and React's provider did it already. On coming back to a tab a page stays when it is still the same person, so nothing that they typed there is lost. The page is fetched and not reloaded: a reload sent a form again, and what Ana wrote stood in June's list.
- **An organization has another id in each Hallkeep.** Data moved to that of one to try on would be there in the real one, and no page would show it. Both pages say to move it once, to the real id, and never to go on with a trial's database.
- **`scripts/demo customer` used up the owner's link** and left no way in. It says so, and `scripts/demo link` works after it.
- The agents' page says how the library is installed by its path, what an agent meets when it adds a customer (9, or 6 without a mail server), through which groups the demo's people have the app, how to say yes as the demo's owner, and that a role alone counts at the next refresh.

**Tried from start to end as the page has it:** `scripts/demo`, the commands of step 2, an Express app on Node, `scripts/demo customer`, the script with the three people, a yes as the owner, and Ana taken out of the group.

**Weak:** the browser that CI installs keeps no page, so the tests send the event that a kept page gets, and the measurement in the real Chromium was made by hand.

## Result of 46b-5a (2026-12-29)

**Apps has a second list, "From other organizations",** and each of them a page: whose it is and since when, who here has it, letting in, taking away, and giving it up. An organization that has only such apps is no longer told "No apps yet". Nothing changed in the API.

- **The choice of a role stands by itself** (`console/src/apps/Role.tsx`), for the pages of a customer (42f). It is there for one's own apps too, and only where the app has roles: up to five side by side, more in a list that opens. Somebody who has the app can be let in once more as something else, since access is given for each role.
- **When its owner renames it or turns it off,** the name is the new one at once, and the list and the page say that it is turned off and by whom. Who was let in stays. What the owner itself is called stays as it was in the offer, since the API says it so.
- **Whoever may not give it up** (an auditor, a helper) reads the same page without its buttons. An owner and an admin may do both, so nobody can let in and not give up.
- **Giving up names who loses it first,** five people and the number of the others; while it is turned off, whoever was let in. It says that every sign-in from here ends, that an app which does not listen for sign-outs, or uses SAML, is told nothing and keeps whoever is in it until it ends that itself, and that only the other organization can open it again. The API and the command said that everybody is signed out, for giving up, for closing and for somebody who leaves; they say the same as the page now.
- A link to such an app from a person, a group or an agent leads to this page.

**Left out:** saying yes to an offer in the console; the command and the page for a yes do that. (Built since, below.)

**Result of 46b-5b, first piece: an offer is answered in the console**

- **Where.** On the page of apps, above one's own apps, and only while something is offered. The list of apps waits for that answer, so that it does not move down under a press.
- **Accepting is one press,** since nobody gets in by it. Before it stands, as on the page for an agent's yes, that whoever opens the app is made known to the other organization by name and address; also that it learns the name and id of this one, and that both names are its own words. Then the app's page opens, where somebody is let in.
- **Refusing asks first:** every other offer of that organization goes too, and it can make none for a day. An offer gives the name of its organization and no id, and two can have one name. So the others are listed as "also offered under the name", not as the ones that go.
- **Whoever may not manage apps** sees what is offered, and no button.
- **An offer that was answered meanwhile** opens nothing, and the page says so.
- **The question before a refusal holds the offer it was opened on.** When that one goes meanwhile, the question closes and the page says that nothing was refused.
- **A double click answers one offer.** The next one moves to where the button was, and the second click accepted it too. So each that moves up takes no press before it was in view for half a second (`usePressedAnew`, as for the questions of 33g-2), after a yes and after a no.
- **The names are shown as words, in quote marks,** and a quote mark in one is written as `\"`, so that nobody writes a sentence of ours with their name. Hidden marks are taken out where a name is read from the database, as with every title.

**Left out:** Home does not name an offer that waits, and nobody is told of one by mail.

**Result of 46b-5b, second piece: Notes has real customers, and invites**

- **Both customers are made for Notes** by Robin, with the route of `hallkeep app customers add`. Their owners come in by the letter. At an organization that took the app by an offer, the app's key may do nothing.
- **An editor invites by an address, and gives no role.** Whoever comes reads. Notes asks Hallkeep first whether they are still an editor, and says the same whether the address is known there or not.
- **The key is for Notes alone** and on its server. It still reads what an admin of Northwind Dental reads, which the README, the page for agents and `invite.ts` say. `let_app_make_customers` is off, since nothing here makes a customer with the key.
- **Letters are taken by `examples/app/mail.ts`,** on 127.0.0.1, which prints whom each is for and its link, and sends none. `scripts/demo` got one variable for its port, `DEMO_MAIL_PORT`; by itself it has no mail server, as before. When it was started by itself first, Notes runs and says that nobody can be invited.
- **The link into their own pages** stands on every page of notes, with whom it is for.

**Left out:** signing up as a customer of one's own, which came with 46b-6 below.

**Weak:** the list of such apps does not say whether one listens for sign-outs, so the page names both cases. The line at the top finds one's own apps only, since that list has no search.

**Result of 46b-6: signing up in Notes**

- **"Sign up" stands on the first page,** and is `signUpPath("/")`. Whoever is new shows an address by six digits, says what they and their organization are called, and comes back to Notes, signed in at that organization. Notes makes nothing for it, and is told by the first session.
- **`fill.ts` turns it on** with `own` and `keeps_apart`, after it has given Notes an address for its terms, and Hallkeep writes down what they agreed to. The address is made up, since Hallkeep takes one with `https` only and Notes has none on a developer's machine.
- **They own the organization and only read at first.** Hallkeep gives the app without a role, and Notes gives none. So every page for somebody who only reads says where the role is given, and has a link that signs them in anew: without it the new role would count up to five minutes later.
- **`mail.ts` prints the digits too.** Without a mail server signing up stays off, and `try` says so.

**What is not there:** a role that whoever signs up has from the start. An app where the first person has to be able to work at once would need it at `POST /apps/{app}/sign-up`.
