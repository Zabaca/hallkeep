# 44. Outside logins: Google, GitHub, any OpenID Connect

**Outcome:** people come in with a login they have, and it proves exactly what it proves and no more.

**Read:** ADRs 0002, 0007; RFC 9700; `docs/research/architecture-from-rivals.md` section 4.

**Owns:** `crates/outside`, its modules in `signin`, `store`, `api`, `console`; refusals R11, R12, R22.

## Build

- **An outside login belongs to one organization,** or to an app for its sign-ups. Google and GitHub ready made; any other by its address, its document read by the client of 31 and checked (issuer, addresses, algorithms).
- **Matched on their issuer and subject alone.** An address, even one they say is verified, links nothing by itself: someone who is here already proves that they are, once, and then it is linked. An organization's own login may bring in people of a domain that it has proven (42), as members of that organization only.
- **State, nonce, PKCE, `iss`, audience, the browser that began it:** each is checked, each has a test that swaps it. Finishing in another browser is refused. Their tokens are used once and not kept.
- **Whoever was ended there is not brought back by it** (but with an invitation that is for them, `44-back`). Joining by a login asks what signing up asks (`takes_in` in `customers.rs`), and looks beside the address at the subject as well: another address at the same login is the same person. Test: ended, their address changed at the other server, and back.
- **What it proves** counts for that organization alone, and never for changing the person's own ways in. A second step they did counts only if the organization says that it trusts this login for it.
- **Their server is away, or says no:** a page that says whose fault it is and offers another way.
- Trying it before it is switched on: what came, how it would be read, who it would be.
- A rule that all must come through the outside login leaves the owners another way in, by name.

**Rules from 40-1:**

- **Whatever turns a login off, changes it or removes it holds the organization** while it writes (`Tx::hold`, or by way of `change` or `take_away`). Every change by a person looks once more, under that hold, whether what they came in by still counts; without it on this side a key could be made in the moment in which the login goes. A test in which a key waits meanwhile.

**Rules from 44a:**

- Anybody has an account at GitHub, and at Google unless a domain is named. The console says so before such a login is saved. Microsoft's addresses for everybody are refused, the one for private accounts too.
- A claim that everybody must have is one that only the other server's admin sets, and the page says so. Those that people write themselves, or that every token has, are refused; of one that a server made up, Hallkeep cannot know.
- `outgoing.rs` sends a `User-Agent`: GitHub's API answers nobody without.
- The `Server` that `Back::finish` changed is kept in place of the one before, also after a fault.
- A sign-in counts for the organization whose login has the return address in `Said::came_back_to`. One person is the same `Outsider` in every organization that uses Google.
- `Browser::of` takes the text of the cookie. `KeptFor` in `keys` gives only a hash of it today, also of one that it just made.

## Done when

A whole sign-in against a second Hallkeep, a Keycloak and a server made to lie in each of twenty ways. GitHub and Google are built to their published pages and marked "not signed in to" until someone has.

## On paper (2026-12-28), a proposal

By reading alone: nothing here is built, tried or measured. "Northwind" is the organization whose login it is. "Theirs" is the other server, Google say. "Connected" is somebody whose account there Hallkeep knows. "Means of their own" are a passkey, a password with its second step, or a code by mail.

**Four things carry it**

1. **An account there is known by its subject, or not at all.** What an unknown one gets is a page that says so. That page is the same whatever address came along, and whoever has that address here.
2. **Two things connect an account to a person:** that person's own sign-in, or, for somebody new, an invitation or six digits from a letter. Never an address that came from there, and never an admin.
3. **What is asked of the other server happens before anything is saved.** A login is made turned off, is tried by an admin with their own account, and only then turned on.
4. **Whoever runs that server can come in as anybody who is connected, an owner too.** Nothing in Hallkeep can stop that. So the page says it before the switch, and an agent never turns one on without a person.

### 1. The walk

The button "Go on with Google" stands on the sign-in page under the passkey. It is a link and no form (the policy on forms, 44a). It leads to an address of ours, which keeps what was begun and sends the browser off with a 303.

**Whose logins are shown**

| They come | Logins shown |
|---|---|
| from an app | those of the organization that the app belongs to |
| from an app that named an `organization` (42b), and the app is open there | those of that one instead |
| by `/sign-in?through=ID`, the link that an admin gives their people | those of that one |
| to the bare sign-in page | those of the one organization there is. With several, none: a stranger would read which there are |

Whoever knows an organization's id thereby learns that it uses Google. The id is random, and apps are told it.

**Coming back**

| | What they see | What is written |
|---|---|---|
| **Connected, belongs there** | nothing: they are in, or where they were going | a session with the proof, its login and edition |
| **Unknown account** | "Northwind Dental does not know this Google account yet: **robin@example.com**." Button **I sign in here already**. Below: "I have an invitation", "Use another Google account", and from part 3 on "I am new here", where the login lets in new people | the account, sealed, for this browser, for an hour |
| **Connected, ended at Northwind** | "You do not belong to Northwind Dental any more. If that is wrong, ask an admin there to invite you", and with what the link of that invitation is opened. By subject, so another address there changes nothing | a refusal in the log (`not_a_member`) |
| **Disabled by the operator** | the page of today | as today |
| **They said no there** | "Nothing was sent from Google. You said no there, or closed the page." **Try again**, and the other ways | nothing |
| **Their server is away, or something is set up wrong** | "Google did not answer. Your account is fine." or "Something is set up wrong between Google and Northwind Dental. An admin can mend it, with the number ...", by the crate's `Fault::whose`. Both offer the other ways | the fault, for the admins |

**Somebody known here ("I sign in here already").** They sign in with means of their own, all of it and just now, as for a new passkey (`who_is_fresh`). Then: "Connect the Google account **robin@example.com** to **Robin Vega** at Northwind Dental? From then on it signs you in there. It opens nothing at other organizations." Button **Connect**. Then they go on to where they were going. Somebody who does not belong to Northwind is told so here, and only here, since by now it is they themselves.

**Somebody new (part 3).**

- *With an invitation:* the page behind the link has "Join with Google" beside the passkey. A letter from the installation's own mail server has shown the address already, so nothing more is asked. A link that was passed on by hand shows none, so then the digits are asked.
- *Without one, where the login lets in everybody who comes by it:* "I am new here", then the address with what came filled in, then six digits from a letter, then the name. They are a plain member of Northwind, with no app and no role inside. These are 41's pages and its kind of code.
- *After the digits,* and not before, the address is looked at: known here means "You are here already. Sign in once with what you have, and then connect"; ended at Northwind means the page of whoever left, by the address too; an open invitation there is taken in place of joining beside it.

Choice 4 of ticket 40 asks these digits of an app's customers. **I would ask them of a company's own people too:** they give everybody new an address that counts, so a way back in when Google is lost, and they are what keeps one person from becoming two. The price is one letter each, once, and that without the installation's mail server a login brings in nobody new but by invitation.

**Somebody who was ended comes back, in every way I can think of**

| They come with | What stops them |
|---|---|
| the same account, another address there | the subject, which stays written down when a membership ends |
| the same account, after they or an admin took the connection away, or after the login was removed and made again | the same: the row is kept with the organization, the issuer and the subject, and loses only its login |
| another account, the same address | the digits, and then the address |
| the same account, after the login got another client ID at a server that gives each client other subjects | the address only. Microsoft is such a server (`subject_types_supported` is `pairwise` alone). So a new client ID there turns "everybody who comes" off, and the page says why |
| another account and another address | nothing. Hallkeep cannot know it. Whoever runs that server let them have it |
| an invitation made after the ending | nothing, on purpose |

### 2. Trying it

The return address is shown first, to be copied, since the other server wants it before it gives out a client ID. Then the settings, then **Try it**. The admin goes there and back in the same browser, with everything checked as in a real sign-in, and lands on a page that says:

- who came: name, address, whether that server calls it verified, the subject;
- who that would be here: "Robin Vega, connected on 3 January", "nobody yet, and they would be asked to sign in once" or "they would be let in as somebody new";
- what does not fit, whose it is to mend, and what to write there. The return address that is not registered is the usual one, and that fault stays on Google's own page, so our page names it beforehand;
- which of its accounts could come in: "everybody with a Google account", or "accounts of northwind.example".

**A try signs nobody in, connects nobody and lets nobody join.** What was begun says that it is a try, and the store has no way from that to a session.

**A login is turned on only when it was tried since it was last changed.** Otherwise the first to find a wrong secret is somebody who wants to work. An agent cannot try it, so the person who says yes does, on the page that asks for the yes.

### 3. What an admin sets

**Simple**

| | |
|---|---|
| Which | Google, GitHub, or another login server. For that one: its address, and Hallkeep reads the rest and says what it found |
| Client ID and secret | with a line on where they are found. The secret is never shown again |
| Google: only accounts of this company | asked, not hidden. Empty has to be said: "Everybody with a Google account can then reach the page that says you do not know them" |
| Who may come in | **People who are here or invited** (usual), or **everybody who comes by it**. The second only where the login is narrowed: a company at Google, or another server. Never for GitHub, or Google for everybody |
| On | "Whoever runs this server can come in as anybody here who uses it, as an owner too." |

**Advanced:** the words on the button, a claim that everybody must have (44a's `OnlyWith`), trusting its second step (below), everybody must come through it (below), removing it.

**Turning it on lets it count:** `outside_login` goes into the organization's rules in the same change, and comes out when the last login is off. Two switches for one thing would leave a button that leads to "not enough".

**Its second step.** Today a proof by an outside login never asks for a second step, whatever the rules say. That is too much once there are such logins. Where the rules ask for one, turning a login on asks: "Does everybody there show a second step?" **Yes, I trust it** and it counts as now. Without that it cannot be turned on in the first parts, nor a second step be switched on for all beside it. Part 5 adds the third answer: Hallkeep asks for its own second step after it. Reading what that server says of it (`amr`, `acr`) is left out: Google sends it only when it is asked for and switched on in its settings, and every server has words of its own.

**A sign-in that has to be recent** (a risky change, a yes to an agent, "sign in again" for an app). Coming back from Google in one second proves that a browser was open. So for these an outside login counts only when that server says when they signed in (`auth_time`), and that is recent. Google says it only if asked in the parameter `claims` and switched on in the settings there, which the crate does not ask today; GitHub never does. Whoever has no such login shows means of their own. The proof's own time stays when they came back, and it never counts as "just now" without `auth_time`. That is a line in `core`, for two readers.

**Everybody must come through it** (part 5). A rule with `outside_login` alone, and beside it, by name, the owners who may still come in with a passkey. At least one has to be named who has one. Whoever turns it on has come through that login themselves within the last minutes. Until part 5 a rule with it alone is refused, as today.

### 4. What waits for a person when an agent does it

| At once | Waits, **also in an organization that lets its agents do without a yes** |
|---|---|
| Making a login that is off, changing or removing one that was never on, reading the settings without the secret, the words on the button | Turning one on. Whatever changes who is believed or who may come: address, client ID, the narrowing, "everybody who comes by it", trusting its second step |
| Going back from "everybody who comes" to "here or invited" | Everybody must come through it, and which owners need not |
| | A new secret for one that is on, turning it off, removing it: people may be unable to sign in |

The left side of the first row is safe because a login that is off believes nobody, and a try believes nobody either. **A new risk, `believes_others`,** since "everybody signs in by other rules" does not say what happens. The secret waits sealed and is shown to nobody, not even to whoever says yes.

### 5. Changed, off, removed

| | People who are signed in by it | Their connections | What was let in through it |
|---|---|---|---|
| **Off** | their proof ends at that moment, as 40-1 built. Own means go on | stay | shown before, with a tick for each: ended in the same step |
| **On again** | sign in anew | as they were | |
| **Client ID, narrowing, trust changed** | the same as off: another edition | stay | the same page |
| **The address of the server** | cannot be changed. Another server is another login | | |
| **A new secret, the words on the button** | nothing | stay | |
| **Removed** | the same as off | the account stays written down without its login, only so that whoever was ended is known again. It goes when the membership's row does | the same page |
| **Somebody is ended** | everything there, as today | stays written down | |
| **Somebody takes their own connection away** | their proof by it ends | loses its login | their log and Northwind's say so |

**The page before "Turn off"** says three things:

1. **Who could not sign in any more:** "12 people have nothing else, among them the owner Sam Ito." **It is refused when no owner is left who could come in by the rules as they are then.** The operator's command stays as the way out.
2. **What was let in through it:** the agents, each with all its keys, as soon as any key that it has or had names this login, with whose they are; those that are ticked end in the same transaction, under the same hold on the organization.
3. **What is not in that list:** "Whoever came in by it may also have invited somebody or made them an admin. See what was done since 3 December", with the log for that time.

**A passkey that somebody added is not in it, and here is why not:** adding one asks for means of their own in full, and an outside login is none. So whoever runs that server cannot have added one. A key made later with that passkey is the person's own. A test holds that: with a proof by an outside login beside an old one of their own, no passkey is added.

### 6. What is kept, what a stranger costs, the walls

| What | Where | How long |
|---|---|---|
| Settings | `outside_logins`: the organization's alone. Each new column is put on a side (`outside_login_harmless`) | |
| The secret | a table of its own, sealed for its row | until a new one |
| When it was tried, as it is now | beside the settings, harmless, and gone with every change that is not | |
| What was begun | `outside_begun`: hash of the state, the browser, sealed text, which login and edition, whether it is a try, where they were going | 10 minutes, taken out in one statement as it is looked up |
| An account that nobody knows yet | the same table, another kind: issuer, subject, name, address, sealed | an hour, one for each browser and login |
| Who is connected | `outside_people`: organization, login or none, issuer, subject, person, since when. One person for each account of a login | as the membership |
| Their document and keys | in memory, for each login | an hour |

- **Walls:** the settings and the secret are read in the organization's scope, and by a purpose of its own that finds one login by its id for the sign-in page and gives neither the secret nor the narrowing. `outside_people` is found by login and subject under a purpose of its own, and otherwise belongs to the person; the organization's admins see since when somebody is connected and the address that came, and not the subject.
- **A stranger can have us ask the other server** only with a state that this browser was given ten minutes ago at most, once each. Counted for each network, as every sign-in that is begun. At most 50 such questions are on their way at once in each copy, of which 10 for one organization, and none holds a connection to Postgres while it waits. When all are taken: "Many are signing in with Google just now".
- **What they send back is outside input:** the crate's limits hold, and the page shows it as text.
- **Whoever runs the other server learns** when their people sign in, and through which organization's client. The page of settings says so. They learn nothing of other organizations (R22), and an unknown account is told nothing about any address.

### 7. The cut

Sizes are guesses from what codes by mail and SAML took, tests included.

| | What | Lines | Needs |
|---|---|---|---|
| **1** | **An admin sets one up and tries it.** 0055 and R60: the settings, the secret, what was begun; `GET`, `POST`, `PATCH`, `DELETE /outside-logins` and the secret; the way out, the return address, the page of the try; the crate joined to `outgoing.rs`. It cannot be turned on. **Of use at once:** somebody with a Google account can sign in to it for the first time, before anything rests on it | 1,300 | |
| **2** | **A company's people come in by it.** Turning it on (with a yes), the button, connected people, "I sign in here already" and **Connect**, the refusals, off, change and remove with what was let in, `auth_time` for a recent sign-in, the second step only where it is trusted. Two readers | 1,500 | 1 |
| **3** | **Somebody new:** by an invitation, by the digits, whoever was ended, "everybody who comes by it". Two readers | 1,300 | 2; 41 part 1 for the digits |
| **4** | The console's pages, the command, the page of one's own ways in with taking a connection away. The page that changes the client ID says, before it is saved, that nobody new comes in by the login any more unless "everybody" is said again | 1,300 | 2 |
| **5** | Everybody must come through it, with owners by name; Hallkeep's own second step after it. Two readers | 900 | 2 |
| **6** | Google and GitHub for the customers of an app: `Taken`, which customer takes it, signing up with it through 41's `sign_up`, which gets the account beside the address | 1,300 | 3, 41 part 2, 42c |
| **7** | In a configuration file: settings without the secret, and never "on" for one that nobody tried | 500 | 4 |

If part 2 grows past 1,500, removing goes to part 4, and a login that was on can until then only be turned off. A real company can use it after 1 to 4. Before 6, whoever attacks 44 tries a maker who uses the same client ID and secret at a site of its own.

**45 needs of this** `outside_people`, `outside_begun` and the pages of part 2 and 3 with another crate in front. So the pages take "who came" as a value, and nothing in them knows OpenID.

**R60, as I would write it:** Somebody who is signed in, connected or let in by an account at another server, when that account is not connected to them here; by an address that came from there, whatever that server says of it; in another browser, twice, from another login's return address, or after the login was changed on the way; as somebody who was ended there; by a login that is off, or in a try; an account that is connected without the person's own sign-in, or to somebody else than the page named; a login that an agent turns on, or opens to more people, without a yes; and one that is turned off with nobody told what came in by it, or with no owner left who can sign in.

**Tests that decide**

- Two people, one address there: neither gets the other's place, before and after "Connect".
- The unknown account's page, byte for byte and by the clock, for an address that is known, invited, ended and new.
- Ended, the address changed there, and back; the same after the login was removed and made again.
- Fifty come back with one state: one is let in. The return address of another organization's login. The browser of an admin who is trying, used for a real sign-in, and the other way round.
- Turned off between going and coming back; between coming back and "Connect"; while a key is being made by somebody who came in by it.
- A whole sign-in against the second Hallkeep and the Keycloak of 44a, now through the program, and the twenty lies through the program for one of each kind.

### 8. Left out of the first version

- **Signing out there when somebody signs out here,** and the other way round. The page of signing out says that Google keeps them signed in.
- **Groups and roles from there.** What an account may do is said here.
- **Name and address kept up to date from there.** They are read once, when somebody joins.
- **Narrowing GitHub to an organization there:** it takes a further right to read, and another call.
- **Going straight on to the only login,** without our page.
- **A domain that is proven (42g)** as a reason to be let in: "everybody who comes by it" is for a server that the organization answers for, and needs none. For Google and the customers of an app it is a part of 6, once 42g is there.
- **Starting from the other server's side.**

**Looked up today** (Google's document and page on OpenID Connect, Microsoft's document for all companies, 2026-12-28): Google's subjects are the same for every client and never reused, and `hd` is the claim to go by; `auth_time` and `amr` come only when asked for in `claims` and switched on; Microsoft's subjects are `pairwise`. The last is from its document alone, not tried.

**Not known:** how Google behaves when `claims` asks for what is not switched on; whether people understand "connect"; how long an answer from Google or GitHub takes from a small server, on which the 50 at once rests.

**What I need from the lead**

1. Whether everybody new types six digits, a company's own people too (section 1).
2. Whether turning one on waits for a person even where agents need no yes (section 4).
3. Whether part 1 may go to `main` as a login that can only be tried.
4. Numbers for three later migrations: parts 2, 5 and 6.

## 44a. The crate alone, ahead of the rest (2026-12-27)

As 32a and 33a did: `crates/outside`, which nothing uses yet, with no page, table or route. **Owns:** that folder, `tests/outside` for its servers, its line in `crates/hallkeep/tests/dependencies.rs`.

- **It never reaches the network itself.** What it wants to ask it gives as a request, and the program's one client (`crates/hallkeep/src/outgoing.rs`) sends it, as in `scim`. What comes back is outside input: sizes, depth, time and count of keys have limits.
- **Steps:** a login's settings read and judged; the address to send the browser to, with state, nonce, PKCE (S256) and what to keep meanwhile, bound to the browser that began it; what came back judged (state, `iss` of RFC 9207, code or their error); the token request; the ID token judged (signature by keys of their document, algorithm from a list of ours and never from the token, issuer, audience, `azp`, nonce, times with a small allowance, `auth_time` and `acr` where asked); what was proven, as a value.
- **What it gives** is an issuer, a subject and claims marked as theirs. An address that they call verified is only a claim of theirs: the type makes it hard to take it for one of ours.
- **Google and GitHub ready made.** GitHub is no OpenID Connect: its own steps, the numeric id as the subject and never the login name, addresses from their own call.
- **A server that lies in each of twenty ways,** and a real one: a second Hallkeep, and a Keycloak in a container. Not signed in to Google or GitHub: marked so.
- Refusals are listed for `docs/refusals.md` under R11, R12 and R22, with the test beside each.

**The shape, approved 2026-12-27 (PR 114).** What 40 and 44 have to hold to from it:

- **Each login has a return address of its own**, never shared. Where a server does not say who it is when it sends somebody back, that address is all that tells two servers apart.
- Somebody is known again by issuer and subject of that login. An address of theirs is a claim, and its type cannot be compared with ours.
- What was begun is taken out as it is looked up, counts ten minutes, and is bound to the browser. The browser is sent off with 303, and the page that receives it back sends no referrer.
- When only the call for name and address fails, whoever is known here gets in; a first sign-in stops and says why. At GitHub that call is the sign-in.
- A login can be limited to one company's domain at Google, judged by the signed token. Microsoft's shared addresses are refused at set-up.

## Result of 44a

Built 2026-12-27: `crates/outside`, with nothing that calls it yet. Its page (`src/lib.rs`) has the steps and what whoever uses it has to hold.

**What 40 and 44 have to know**

| | |
|---|---|
| Sending | `Sends` is for the one client in `outgoing.rs`, which today looks at no answer. It has to give back at most `LONGEST_ANSWER`, follow no redirect and try nothing twice |
| Keeping | `Server` is kept per login for an hour (`is_stale`); without the one that `finish` changed, a made-up key is asked for each time. `Begun::text` is sealed and kept under `Begun::by` |
| Saying | `Fault` says what is wrong and `whose` it is to mend. A fault is safe to show and to log. Nothing that the other server wrote is in it |
| No name or address | `Said::claims` is a `Fault` when they could not be read, which is not the same as there being none |
| The button | Chromium applies our `form-action` also to where a form's answer leads. So the way to an outside login is a link, or goes through the page of `forms-lead-on` (PR 118) |
| The return address | No two logins share one: a unique column. `Said::came_back_to` tells two organizations apart by it and by nothing else |
| The issuer that was found | `NotFound::names` is the other server's word: shown as plain text, never as a link and never filled in by itself |
| The browser's cookie | Random and made by us: `Browser::of` refuses an empty one and cannot tell more |
| Trying a login | `Server::told` is for the admin's page. `names_itself` is false at GitHub and at many small servers |

**Decided here**

- **RS256, PS256 and ES256**, and only those that the server's document names too. One that signs with something else is refused when it is set up (`CannotDo`), and so is one that needs a key of ours in place of a secret, or a request handed in beforehand.
- **`azp` of another app is refused**, also when the token is for us alone. Several apps are taken when `azp` is us: Zitadel writes its tokens so.
- **An ID token of another `typ` than `JWT` is refused**, so that no access token or word about signing out passes for one.
- **One claim can be made a condition** (`OnlyWith`), as `hd` is at Google. It counts only in the signed token, as text. Those that people write themselves, or that every token has, are refused.
- **When no known key signed a token, the keys are asked for again at once, up to three times in a minute.** A new key can have a new name, the old one's or none. Keycloak makes a key when it first signs with it, which is just after the login was looked up, so the first sign-in of an admin who tries it would have failed. When two people come at once there, it makes two keys, and the second can come to light only after the first was asked for.
- **The clocks may be a minute apart.** So `auth_time` may be a minute older than was asked for. How long before the sign-in a token says it was made is not looked at: Microsoft's published tokens are dated five minutes back, and the nonce ties a token to its sign-in.
- **Google and GitHub are taken by name alone** (`KnownByName`), not as just another issuer: who somebody is there would otherwise be known in two ways.
- **What nobody sees** is left out of a name or an address, by `core`'s rule for names, and refuses a subject.

**Checked with:** a server that tells each of the twenty lies in several ways, and signs somebody in once the lie is taken out (`tests/all/lies.rs`); a second Hallkeep (`crates/hallkeep/tests/outside`); Keycloak 26.8.4 (`scripts/test-outside`, in CI), with each of the three algorithms. Every mutant of the crate is caught but one that changes nothing. The fuzzers `outside_coming_back`, `outside_told` and `outside_id_token` ran 100 seconds each, over 6 million inputs, with no crash.

**Not checked**

- **Nobody has signed in to Google, GitHub or Microsoft.** Google and GitHub are built to their published pages as they were on 2026-12-27.
- Keycloak counts `max_age` in whole seconds: whoever signed in there within the same second is not asked again. `auth_time` says so truly.
- That GitHub says who somebody is in an ID token too is not in its pages, and is not used.
- Signing out there when somebody signs out here, or the other way round, is not part of this.

## Result of part 1

Built 2026-12-28: an owner or an admin adds a login by the API, enters its return address at the other server, gives client ID and secret, and opens `try_address` in their browser. They go there and back and read who came. It cannot be turned on, by nobody and in no way: there is no such route, no such function of the store, and a new login has `disabled_at`.

**Where things are:** the settings in `api` `outside_logins.rs`, the pages in `signin` `outside.rs`, what is kept in `store` `outside_settings.rs`, the sender in `outgoing.rs`. The words on who could come and what is given away stand once, in `outside` `words.rs`, for the API, the pages, and later the console and the command.

**Decided here**

- **What came is shown at the return address itself.** The crate's page says that whoever comes back is led on at once, so that the code does not stay in the address. But then what came would have to be kept, and a try keeps nothing. The code is used up by then, the page sends no referrer (`no-referrer`, also when something went wrong), and nothing on it leads to another site.
- **"Before anything is saved"** is `kinds` in `GET /outside-logins`: for each kind what that server learns, whose accounts could come, what whoever runs it can do. The page of the try says it again before the button. The console's page comes with part 4, and takes the same words.
- **One can be read by itself** (`GET /outside-logins/{outside_login}`), which the paper did not have: only so can a change be tied to what was read.
- **Which server it is never changes.** So the page of one that calls itself something else says to add another login.
- **`believes_others` comes with part 2.** In part 1 nothing would wait: a login that is off believes nobody, by section 4.
- **Everything that was begun names its version of the login.** The page looks before it asks the other server, and the store looks once more as it writes down that it was tried.
- **The document of a server counts an hour in each copy.** Whoever mends something there and tries again within the hour can still read the old fault for keys and addresses that were found, but never for one that was not found: only what was found is kept. At most 100 servers are remembered in a copy.

- **The log says where a login leads,** at adding, at every change and at removing: `set_up` has the kind, the issuer, the client ID, what it is narrowed by and whom it lets in, and the sentence names the server. The title is whatever somebody called it.
- **A server that is not found is shown by its issuer as it was entered,** before anything is said of whoever runs it.
- **What is known of a server counts for one version of the login.** After a change it is asked anew.

**Checked with:** a server made up in the test, through the pages and the database, that signs with another key, answers another sign-in, speaks to another app or for another server, refuses the secret, or answers nothing. The first test compares every table before and after. Broken by hand, one at a time, and each seen by a test: a session begun by a try, no look at who set off, at which login's address they came back, and at the version.

**Not checked**

- **No real server through the program:** the made-up one stands where the sender is, since the program takes no certificate that the machine does not trust. Keycloak and a second Hallkeep are asked by the crate's own tests only. Nobody has signed in to Google or GitHub, still.
- In a real browser (`tests/browser/journeys/onward.spec.ts`, three of them) somebody goes as far as GitHub's address, where the browser is stopped, and comes back with a no. A yes is walked only without a browser.
- That fifty questions at once are the right number, and how long a small server takes.

## Result of part 2a, the way in

Built 2026-12-28, on part 1. Part 2 is two pull requests: this one (0062) is all that somebody meets who comes by an outside login, and 2b is the switch. **Nobody can turn a login on yet but with SQL, as whoever runs the database:** a trigger of 0062 refuses it to the program, whatever a route, a file, a key or a yes would say, and 2b takes that trigger away in a migration of its own.

**Where things are:** the pages in `signin` `coming.rs` (from "who came" on, nothing there knows OpenID), what is kept in `store` `outside_people.rs`, the walks in `hallkeep` `outside_coming.rs`.

**Decided here**

- **Coming back, an unknown account is led on to a page of its own,** `/outside/account/{id}`, for this browser and for an hour. So the code leaves the address, and the page can be loaded again after signing in.
- **"Just now" is what somebody showed by themselves.** A yes to an agent, a risky change, an app with `prompt=login` or `max_age` and one with `ForceAuthn` pass over an outside login, however short ago. Whoever may only come by one, where the rules take nothing else, shows a passkey for these. (Part 5: for an app it counts where that server says when they signed in.)
- **An organization's own rules do not have to take what somebody connects with:** showing who they are here is enough, by means of their own in full.
- **The button is not shown** where means of one's own are asked for, nor to whoever came by that login within the last fifteen minutes and was asked for more: it would lead round in a circle.
- **The other server's faults are written down** for the admins, with the number that the page shows, and as often as other refusals of strangers. Somebody's own no is not.
- **One account is one row in an organization.** With two logins there at one server, connecting it by the second moves it there, and only the person themselves can. By the first they are then asked to connect again. Two such logins are of no use that I can see.
- **The turns to ask another server are counted by organization:** 50 at once in each copy as before, of which one organization has 10 at most, and whoever waits for one of these takes none of all others'. So one slow server holds up its own organization alone. Five that are slow at the same time, each with ten people who wait, still hold up everybody, for as long as an answer may take.
- **An organization that has ended** has no button, no way out and no way back in, by the walls of 0062, and what is known of its accounts is removed with it.
- `?through=` shows the logins of the organization that it names, also on the way to an app that does not open through it.

**Changed after the first reading** (hk-r10b-2, 2026-12-29)

- **What takes away the ways in of a person takes the connected accounts too.** A recovery that removes what was there takes them all off, whoever joins after they were ended is asked about each like about a passkey, and `/ways-in` names each (which login, where, the address, since when, last used) and takes it off. The question of a recovery names them too, for whoever would keep what they had.
- **The row stays without its login,** so that whoever is ended later is known by it still. So an account that was taken off can be connected again by that person alone. If it was somebody else's all along, they cannot connect it to themselves there: the page sends them to an admin, who can do nothing about it before part 4.
- **It counts at every place that ends or lists what gets somebody in, or here is why not.** Taking one off ends all other sessions, the recovery links that wait and what the login proved in the session that goes on, like a passkey. A new passkey, a new password and "Sign out everywhere else" leave accounts as they leave the other passkeys, and their pages promise no more. The advice to add a second passkey does not count them: they are no means of one's own. The report on leaving is about apps and keys, and whoever was ended comes in by no account. An admin's page of a person says nothing of how they sign in; since when they are connected comes with part 4.
- **The pages before Connect say when the other server does not call the address verified,** and show the name there beside the address.
- That a waiting account is taken only as of the edition that it came by is looked at twice, there and by whether the login still stands as it was. A test holds the first by itself: `outside_people::nothing_is_connected_but_by_whoever_belongs_there_as_it_is_now`.
- **The account and the number that a session is held against are read at one moment** (hk-r11-1, the same day), so nobody who is on their way back when an account goes gets in by it. Every other place that reads that number was looked through: each reads it in one statement with what was shown, or behind the hold on the person.

**And after the second** (hk-r12-1, the same day)

- **Each button says whose login it is:** "Go on with Google", and under it "The login of Northwind", on the page of an app and at `/sign-in?through=`. A test in the program holds it, `oidc::a_button_for_an_outside_login_says_whose_it_is`.
- **"You said no there" is said only to whoever said no.** Anybody else whom the other server turns away reads that it let nobody in, with a number, and an admin finds the entry by it.
- **The log keeps apart what the other server told us and what a browser brought in the address.** Of the second it says that anybody can write that and that the login should be tried before anything is changed. The entry has `brought_by_browser` for it.
- However often somebody goes round, one network writes 300 such entries at once at most, and `outside_coming::only_so_many_faults_of_a_server_are_written_down` holds that now.
- `outside_try::what_a_browser_brings_back_is_written_down_nowhere` was red now and then beside other tests in one process. `tracing` asks only the one listener there is, on the thread that comes by a line first, so another test's thread could settle that nobody listens. The test keeps a second listener now.

**Checked with:** the made-up server of part 1, and one check after the other broken by hand, twenty-two of them. All but one were seen by a test. That one, that the browser is the one that left, is looked at twice, here and in the crate, and one of the two is enough. The page of an unknown account took 48 to 49 ms at the median for each of four kinds of address, 150 times each in turn.

**Not checked**

- That ten at once are enough for a large organization on a Monday morning. A sign-in asks two or three times, and with an answer in 200 ms ten turns are some twenty sign-ins a second.
- **No real server through the program, and nobody signed in to Google or GitHub,** as in part 1.
- In three real browsers somebody leaves by the link and comes back with a no. The pages after a yes were looked at once in one browser, at two widths, light and dark, and held to WCAG AA by axe. No test does that again.

## Result of part 2b-1, turning off

Built 2026-12-29, on part 2a. Part 2b is cut in two: this one turns a login off, and 2b-3 turns one on (0083). Until then only whoever runs the database turns one on, and this has no migration.

- `POST /outside-logins/{outside_login}/turn-off` is an admin's word and **works at once**. Nothing is counted before it: the other server may have been broken into. The edition goes with it, and with that everything that it proved. One that is off stays off and says nothing twice.
- `GET /outside-logins/{outside_login}/let-in` says whom it let in, and **the same before and after:** who is connected and since when, how many of them have to set something up or need a recovery, and the agents that go on, by any key that they have or had. Named agents end in the same step (`end_agents`) or later.
- When none that is on is left, **the rules take no outside login any more.** Rules that took nothing else become the usual ones, with their second step.
- **Refused when no owner could come in any more** who came by it, with what to do then. An owner who comes by another login that is on, or has means of their own, is enough. An owner of the last seven days counts to nobody but themselves, so they turn it off signed in, and the refusal says so to the operator too.
- **An agent waits for a person, also where agents need no yes.** Whoever says yes reads the counts. They are not held against the yes: whoever turns it off means it, however many came by it until then. Where the request has become another one meanwhile, whoever reads it anew reads the counts of now. Whoever reads the list of requests and may not ask for the counts is told that an admin reads them, and the log has none. When somebody else turned it off first, the request says who.
- While one is on only its title changes. One that somebody is connected to, or whose agents go on, is not removed: by it they are found. Part 4 removes such a one.

**Other than on paper**

- **No name stands beside "has nothing else".** Section 5 names the owner among them. What somebody has to sign in with is theirs (ticket 24), so it is counted, and whoever joined within seven days or has not said that their address is theirs is counted apart.
- **A new secret for one that is on is in 2b-2,** with everything else that takes an owner's word. Until then it is refused like any other change.
- The agents are listed by the logins that stood behind a key. **Not listed:** whom somebody invited while they were in by the login, and what they changed. The audit log has it, and the text of the address says so. A passkey is not among it, since adding one asks for means of one's own.

**Not there yet**

- Apps are told nothing. Whoever is in one stays there until it asks again. The page of the yes says so.
- The console has no button for it: part 4.
- What an organization of thousands waits for the counts was not measured. They end after five seconds. Whoever turns it off themselves waits for no count.

## Result of part 3, somebody new

Built 2026-12-29, with migration 0081, on parts 6 and 3 of ticket 41. Nobody can turn a login on yet (2b-3), so nobody meets it before that.

**Where things are:** the pages in `signin` `coming/new.rs`, nothing there knows OpenID; what decides in `store` `outside_new.rs`, one function for the page and for the button, asked again behind the hold on the organization; the walks in `hallkeep` `outside_new.rs`.

**Decided here**

- **An invitation goes with somebody as what they are on the way to.** "Join with Google" on its page keeps the link's hash as a request, and the address that leads out names the request, never the link. So the way out and the way back are those of part 2.
- **The digits belong to the account that waits,** not only to the browser (`email_codes.account_id`), and go with it. For a link that was passed on by hand they go to the address that was invited, whatever the browser sends.
- **Without the installation's mail server a link that was passed on by hand joins without digits,** and the address is kept as one that was not shown, as it is with a passkey.
- **An account that was somebody's there says "You do not belong to Northwind any more". An address that was somebody's says less:** "Somebody belonged there with it before, or still does", as signing up does, since a member may have an address that they never showed.
- **Whoever holds an invitation and is known already signs in once** and is led back to the invitation, to join as who they are, or to the page that connects, if they belong there.
- **Whoever was ended and is invited again comes back by the account, if it is all they have** (`44-back`). They open that invitation with it, by "Join with ..." on its page or by the way there that a sign-in begins, and are the person they were in the place they had, with what the invitation says and nothing of what they had. Without an invitation the account opens nothing, as before.
  - *For them, and made since they left.* The address of the invitation has to be one of theirs, and not somebody else's by now. This is stricter than for a passkey, which takes any open link: whoever runs the login says whose the account is, and the address is what the admin meant.
  - *Nothing else, and nowhere else.* With a passkey, a password, a second address or another account, and as somebody who belongs to another organization, they sign in with that first. Else whoever runs one organization's login could say in their name that a passkey is not theirs, and take away what opens another organization. The page says what brings them back: an invitation to the address that they had there, and with it a passkey or what else they had, or a code to their address where somebody here takes codes. It says too that they can join as somebody new, whom no app knows from before and whom this account does not sign in.
  - Whoever else was signed in as them is out, as when somebody joins with a passkey.
  - *Not by an invitation of an app's key.* What an admin took away is not an app's to give back, by an account as by any other way. Nor does such an invitation take in as somebody new whoever was ended there, wherever else they belong and whoever sent the letter. That is asked by the address that they have there, by those that they have shown, and by those that stood there before (`earlier_addresses`, 0092). The last are written down with the membership, since the log is shortened, and go when an owner takes out the name: from then on nothing says whose the address was, and the key's invitation takes them in. The key is not told. An admin's own invitation from before the end takes them in no more than the key's, and one sent since does. One function says so for each way to join by a link (`takes_in_new`), and one question stands behind it, behind signing up and behind an account that comes with digits (`had_here`): nobody new comes in by an address that somebody had here before they were ended, unless an admin has invited it since. The address is compared as it is written, so another with a plus sign in it is another one.
  - *Borne:* whoever runs the login and holds an invitation to somebody's address can come with that person's account, and learns by the yes or no that they have something else to sign in with or belong elsewhere, never which. It follows from the rule.
- **Whoever has an address that is known here, but perhaps elsewhere,** reads both at once: they sign in, and connect the account if they belong there, or need an invitation if not. Which of the two it is, is not said.
- **Whoever comes uninvited is marked as a stranger,** by the same function as whoever signs up, and gets no app by coming. So until a person has let them into one, an agent that would open one to them waits for a yes. This holds in every organization, also where no app that signs people up into it has them wait: of several apps the strictest counts. Nothing is asked for in their name: they press the button on the app's page.
- **The domains of an app that signs people up into the organization hold here too,** of several apps all of them, and also while its signing up is off: its rules stay as they were set, and turning it off lets nobody in by another way.
- **The words say how they came:** "came by themselves, by "Google"", in place of "signed up from outside", which is not so of a company's own people. The login is read from the log, and left out when the log does not have it any more. In the letter, the command and the console it is "came by themselves", without the login.
- **An invitation gives its role by a login as it does by any other means.** For member, auditor, helper, admin and owner alike: Hallkeep has no rule that keeps a role from coming in by an outside login. The rules hold for the whole organization, and where they do not take one, nobody joins by it, whatever the role. An owner who joined so has no means of their own, and is not counted as one who can still come in when the login is turned off (`no_owner_left`), until they have made one. When part 5 brings a rule by role or by name, joining has to ask it too.
- **Another client ID at any OpenID server turns "everybody" off,** unless the same change says it again: which servers give each client other subjects is not kept.
- Letters and joins count under 41's limits, with the login in place of the app, and throwaway domains are refused alike.
- **Two entries in the log:** `joined_by_outside_login`, or that of the invitation, and `outside_login_connected` with the account's address, as for whoever connects one. The page to join says that it can be read there, and it goes with their name (0084).
- **"Join with" on an invitation says at which host the login is,** in the words of every other button to one.

**Found on the way, and mended:** the pages of part 2a named the server where they meant the organization ("login.example.com does not know this Google account yet"). `door.html` set a `place` of its own, which hid the page's. It has another name now, and a test reads the headings.

**Checked with:** the made-up server of part 1, and twenty-two of the lines that decide broken by hand, one after the other. Eighteen were seen by a test. The other four are looked at twice, and one of the two is enough: the edition of the waiting account, that the login still stands, that an account is used up once, and that the rules take the login (by the page of an invitation).

**Not checked**

- No real server, and nobody signed in to Google or GitHub, as in the parts before.
- The way back from the other server, in a browser: the program asks it by https alone, and a test has no server that the program would trust. `journeys/outside-new.spec.ts` walks the pages in three browsers, and puts the account that came there itself. The way back is walked in `outside_coming.rs`.
- How long the page takes for a known address and an unknown one after the digits: by then it says which it is.

## Result of part 2b-2, what has to hold before one is on

Built 2026-12-29, on 2b-1. Nothing of it turns a login on: that is 2b-3 (0083).

- **Whose turn it is to ask the other server.** 50 questions at once, 10 for one organization, 20 from one network. A network from which somebody signed in within 14 days goes first, one that nothing is known of next with no more than 3 at once, and one whose codes the other server refused last: three noes, each within a minute of the one before, and all such networks of an organization have 5 of its 10 turns together. A sign-in takes one no away. Only the other server's no counts, and no "Cancel" and no answer of ours. Only somebody who was let in here counts as signed in, and not whoever has an account there. Organizations whose servers took over 3 s have 25 of the 50 turns together for a minute. Somebody waits for 7 s, where it was 3.
- **Measured** through the pages, 60 people of one office at one moment, a server that takes 1 s for each: all 60 are in after 6 to 7 s, with nobody else there and with 1, 5 or 40 networks beside them whose codes are refused. Before, 40 of 60 were in with nobody else there. An office that nobody signed in from before has less of a claim, and can wait longer.
- **Borne:** somebody inside an office's own network can slow that office, for one organization and for as long as it goes on. A few refused codes there slow nobody.
- What is known of networks is in the memory of each copy of the program and gone when it starts again.
- **A server that does not answer** when it is looked up is not asked again for 10 s, for that login and its version, so a changed address is asked at once, and an admin's try always asks. With 5 or 8 silent servers 80 of 80 people of another organization were in. An answer that fails to come to a code makes nobody silent, since anybody can bring a code: the server is only looked up anew, once in 10 s. GitHub has nothing to look up, and is taken for silent by such an answer.
- **An outside login and means of one's own stand beside each other in a session, each with its own time.** A passkey shown now makes an older sign-in by the login no younger, so where the rules take only the login, an app that asks for a new sign-in gets one there. The page that says "Wiki asks for another way to sign in" has the button to it. That button stands there, and in place of what somebody has, only where an organization that they come through takes nothing else, and it is that one's.
- **A button says at which host its login is,** "At login.northwind.example, the login of Northwind Dental", for every login but Google and GitHub, whose hosts stand in the program. No other login is called one of those two names, in whatever letters that read the same. The host is the one that is asked: an issuer whose host a browser would read as another one is refused.
- **The log of the organization says more.** Which outside login somebody opened an app by (`login` in `app_opened`). Which account somebody connected or took off, by the address that came: the page of "Connect" says that whoever may read the log can read that: owners, admins, helpers and auditors. When an owner takes out the name of somebody who left, that address goes too (0084). And whoever was ended here and comes by the login is in it with the number that they read (`outside_login_refused`), where before only whoever runs Hallkeep found it.

**Not there yet**

- The table of letters that read the same is short, and grows by hand.
- Titles from before are not looked at again. 2b-3 does that when one is turned on.

## Result of part 2b-3, turning on

Built 2026-12-29, on 2b-2, with 0083. From here on an organization can use an outside login, by the API.

- `POST /outside-logins/{outside_login}/turn-on` is **an owner's word alone**, with a sign-in by something of their own from the last 15 minutes. An admin's, the operator's and an agent's is not enough. An agent's request waits, also where agents need no yes, and only an owner can say yes to it.
- **Only as it was read.** `If-Match` has to be there. Whoever is second of two who change it and turn it on at one moment is refused.
- **Only one that was tried since it was last changed.** The database holds that too (0083), in place of the trigger that let the program turn none on. Its title is looked at again, so one from before that is called Google or GitHub and is not has to get another first. A login by SAML can be tried and not turned on yet (ticket 45).
- The rules take an outside login from then on, with what they took before.
- **Not beside a second step.** Where the rules ask for one, no login is turned on, and while one is on the rules ask for none and go on taking it. Each refusal says what to do. Part 5 brings the two together.
- **The page of the yes says** where the login leads, that whoever runs that server can come in as anybody who is connected, owners too, who set it up as it is and who tried it, and when. Of owners who were connected before it says how many, how many have nothing else, and how many are left out of that because they joined lately or have not said that their address is theirs. The log has none of these counts.
- **And who joins.** The page of the yes and the API's answer say whom `lets_in` brings in: somebody new only with an invitation, or anybody whose account there is taken, narrowed as it is set. Whoever joins so is a plain member with no role, group or app: there is no setting that gives them more. The page after a try says whether the login is on, and what is next.
- **Another secret for one that is on** is an owner's word too, and signs nobody out. An agent's waits with the new secret sealed, and nobody is shown it.
- **"Sign in again" leads somewhere for everybody.** Whoever came by an outside login alone is told, wherever a sign-in from just now is asked for, that it does not count for this, and is led to a page that says how to get a passkey: by a link to their address, or from whoever runs Hallkeep where no mail is sent.
- Whoever has nothing else that gets them in reads that on their own page of ways in, with the way to add a passkey.

**Other than on paper**

- Since 40-1 an owner who came by an outside login could have the rules take nothing else, and the paper refuses that until part 5. It is refused now, to everybody. No outside login counts for an owner any more when the rules change, however they came.

**Not there yet**

- The console has no button to turn one on or off: part 4. Its page of sign-in rules says that an owner does it by the API.
- `/ways-in` itself asks for something of one's own, so somebody who has only an outside login does not get to it, and reads the way to a passkey on the page to sign in.
- An account that went on to a colleague of somebody who was ended cannot be freed by an admin: part 4.

## Part 5 on paper (2026-12-29): everybody must come through it

Said again and more closely than under "What an admin sets", from the code as it is after 2b-3. Where the two differ, this counts.

1. **What an owner sees.** On the page of the sign-in rules, once a login is on: "Everybody must come through Google". Below it the owners, each with a tick, and their own name ticked and fast: "When Google does not answer, or lets you in no more, only these owners get in, with a passkey. Everybody else waits." Beside it how many people have never come by the login, since those have to do so next.
2. **It is the rule `outside_login` alone, and beside it the owners by name,** `owners_with_passkey`. For an owner who is named there the rules take a passkey too, and nothing else of theirs: no password, no code by mail. For everybody else means of their own open nothing here, and go on opening what is theirs elsewhere.
3. **Only an owner sets it, signed in,** and no agent, no file and no operator: who sets it has to show three things that nobody can show for them. They are among those named; they have a passkey; and they came by that login within the last 15 minutes, so it works for one person at least.
4. **What is said of the others is nothing.** Whether another owner has a passkey is theirs to know. So the page asks to ask them, and no refusal and no count says it of somebody by name.
5. **The names change** by the same word, while the rule stands. That they came by the login is not asked again: it may be away just then.
6. **A name counts while they are an owner here,** looked at with each decision. Whoever loses the role or leaves is as everybody else at that moment, and with the role given back the name counts again.
7. **The last of them stays.** An owner's role or membership is not taken where no other owner is left who gets in by these rules, which asks of each owner by the rules that hold for them. Whoever takes it is asked in the same way: an owner who is here may be here by the login. Nor can one of those who are named remove their own last passkey while no other of them gets in, whatever else opens for them elsewhere. Whoever runs Hallkeep is told of an organization that no owner gets into when the program starts, and not in between.
8. **When that server is away:** a named owner comes in with the passkey, and can let everybody have other ways again, with one change of the rules or by turning the login off. That is an admin's word, as it is for every rule. An agent's request to go back waits for a yes, also where agents need none.
9. **When nobody named is left all the same,** the link made at the machine for another owner adds a passkey to the rules, and takes the names out.
10. **Whatever else is added to the methods, or the last login turned off, takes the names out** in the same change, and the log says so.
11. **Where it is kept:** with the rules, as the ids of memberships, and written only where there are any. A version of Hallkeep from before does not know the word and lets nobody in there, which is what it does with every rule that it cannot read. No migration for the rule. So during an update the older copies let nobody into such an organization, which is right: they cannot say who needs the login and who does not.
12. **Hallkeep's own second step after it.** The rule "a second step" then holds for whoever comes by an outside login as well: the digits, or a passkey of theirs, which is two things by itself. Where it is off, that server's word is enough. So there is no switch "I trust its second step" beside it. Whoever has neither gets a passkey by the way of 2b-3: a link to their address. **This comes with its page, and until then a login and a second step go on refusing each other:** whoever came by an outside login alone is told nothing of what they have, since whoever runs that server may be the one who reads it. So the page has to offer the digits, a passkey and the way to one to everybody alike.
13. **A new sign-in for an app that asks for one** (`prompt=login`, `max_age`, `ForceAuthn`): their server is asked to sign them in anew, and says when it did. See the result.
14. **Not in it:** another answer for each of two logins, naming a group in place of owners.

**Decided against:** naming an owner who has only a password (that is what the rule is there to end); taking every owner without names (whoever makes somebody an owner would open a way past the login without a word).

## Result of part 5, the rule and the names

Built 2026-12-29, on 2b-3, in `core`, the store, the API and the pages of the sign-in. Points 1 to 11 and 13 of the paper hold, but for the page of point 1: the console has none yet, and shows the rule as it did.

- `PATCH /rules` takes `owners_with_passkey` beside `methods` with `outside_login` alone. Two refusals: `only_outside_by_owner` and `only_outside_not_ready`, which says which of the conditions is missing.
- What the rules are for one person is said in one place, `Rules::for_member`. The store asks it wherever a person is judged: opening an app or the console, one's own page, a yes, and whether an owner is left.
- `POST /rules/touches` counts who comes by a login as able to get in where the rules take nothing else. An owner who is named is counted as everybody else, or trying other names would tell who has a passkey.

**An app that asks for a new sign-in**

- **Which way, and why.** `prompt=login` and `max_age` passed over every outside login, so whoever has nothing else got into no such app, and where everybody has to come through the login, that was everybody. Taking the login as it is would tell such an app that somebody is there who may have left an hour ago. So the other server is asked: the sign-in page sends them there with `prompt=login` and `max_age=0`, and it counts only when the ID token says in `auth_time` that they signed in after they left us, one minute allowed for the clocks. The same for `ForceAuthn`. A server that speaks SAML is asked with `ForceAuthn`, and its `AuthnInstant` is held as `auth_time` is.
- **It counts from when they signed in there,** and not from when they came back: an answer can lie in its tab for ten minutes, and an app that asked meanwhile would be told that somebody was there since. Never before they set off, and never after they came back, since clocks differ. A server whose clock is ahead can still make it up to a minute younger.
- **Kept with what they showed** (`session_proofs.is_anew`, migration 0063, a column with a default). An older copy writes none and so counts none, which asks once more and lets nobody in.
- **For an app, and for nothing of Hallkeep's own.** A risky change, a yes to an agent and one's own page go on asking for something of one's own, since whoever runs that server says when. Nor does it count for an app that opens through another organization.
- **Where the server sends no `auth_time`,** they are not let in to that app. The page says that the login does not say when they signed in, that their account is fine, and to sign in another way or give an admin the number. The admin finds in the log that the server has to send `auth_time` in the ID token. Microsoft Entra ID, for one, sends it only when it is set as an optional claim there.
- **Google and GitHub never say it to us,** so they have no button there, and a sentence in its place says so. Where everybody must come through Google, an app that asks for a new sign-in opens to the owners who are named, or who also show something of their own from just now beside the login. The page that sets the rule has to say that (below).
- Any other app is as before: it asks for no `auth_time`.

**The last passkey of a named owner** stays (`last_named_owner`), and the page says to add another first, or to name another owner who has one. Of two who remove theirs at one moment, the second is refused. By this somebody who is named learns that no other owner has a passkey, though nothing else says it. It is said to them alone, with the passkey in their hand, and without it they could not know what to do.

- The same holds for their role, their membership and a date on which it ends, whoever asks for it.
- Not held: a recovery that keeps nothing of what they had, since a passkey can be in the wrong hands. It ends with a new passkey or a password, and whoever runs Hallkeep reads in the program's log that no owner gets in the next time that it starts, and not before.

**Means of one's own beside it.** An organization that takes nothing but its login opens by none of them. It asks for the usual rules all the same (a passkey, or a password with a second step) wherever somebody shows by means of their own who they are: to connect an account, to change how they sign in, and in a recovery. So the rules of another organization of theirs do not stand in for it. Whoever has nothing yet gets a passkey by a recovery that an admin there starts, as in every organization that asks for two things.

**What every sign-in pays for it,** by `scripts/large measure counted` among 100,000 people: nothing where no owners are named. A session begins with 8 rows read, and with 905 for somebody in 300 organizations, as before part 5. The first writing asked everybody whether they are an owner and read 156 and 7,479, more than `scripts/large check` allows, since behind the walls a role is found by all that somebody may see. Now it is asked only where owners are named. Somebody in 300 organizations of which 299 name owners still pays that: 7,477 rows, and 33 ms where it was 28 on the same busy machine. And where owners are named, finding a session by its cookie goes through 156 rows in place of 8, so every page does ([numbers](../numbers.md)).

**Not in the first version: Hallkeep's own second step after the login** (12). Whoever trusts their server trusts its second step, and says so by turning it on. Until then a login and a second step refuse each other, which is safe. Begun and not finished, in no pull request: the branch `44-step`, where `core` can weigh the two and ten tests are red, since rules that name no second step ask for one.

**For the console's page** (4c), three lines:

- "Everybody must come through Google", for owners alone, and under it the owners with a tick each, one's own name ticked and fast, with what is said in point 1. `PATCH /rules` with `methods` and `owners_with_passkey`; `only_outside_not_ready` says which condition is missing.
- Beside it how many have never come by it (`POST /rules/touches`), and that a second step has to be off.
- What happens when that server is away, and, for Google and GitHub, that an app which asks for a new sign-in opens to the owners who are named, and to whoever also shows something of their own.

**Checked with** fourteen of the lines that decide broken by hand, each seen by a test, and a real Keycloak (`scripts/test-outside`), which has somebody type their password again when both words are sent.

**Not checked:** Entra ID, Okta and other servers, on whether they heed `prompt=login` or `max_age=0` and send `auth_time`; and the two new sentences on the sign-in page in a browser.

**The page** stands under the sign-in rules once a login is on. `GET /people?role=owner` gives the owners to tick. What the server would refuse is said before there is a button. **What it says of a new sign-in was found by running it:** where the login never says when, it opens to the named owners, and to whoever shows something of their own when asked and then goes by the login once more, in that order. It says "such as a passkey", since a password and a code by mail are not offered where no organization on the server takes them.

**Not there yet:** who was signed in by means of their own when the rule came is not told beforehand by name.

## From the reading of 40-1 (hk-r16-1, 2026-12-28)

- **Turning a login off or removing it shows what was let in through it:** the agents and the keys that people made in sessions which came by it alone, with whose they are, and ends those that are chosen, in the same step. A proof that ends takes along the session, and an agent rests on the membership: with the login gone, an admin who had come by it was asked to sign in, and the agent that they had let in went on as admin for up to 30 days. Whoever turns off a login because somebody else has its server has to see that. For it, an agent and a key keep which logins stood behind the session that made them.
- Turning off, changing or removing the only login can shut out an organization that takes nothing else, its owners too. R19 looks at the rules when they change, and not at this.
- `judge_opening` always assumes an outside login, also where none is on, so the explainer can say that somebody would get in who cannot.

From the second reading (hk-r12-1, the same day):

- A migration that fills a new column of `outside_logins` with UPDATE gives every login another edition and signs those people out; `ADD COLUMN ... DEFAULT` does not. Settings that do not change what was proven (say, whose addresses may come) stand in a table of their own.
- `is_gone` answers `OutsideLoginChanged` also when the person's own means changed meanwhile, by reading: the log would then blame the login.
- An app whose person came by a login that changed is told "This person may not open the app any more", though signing in again is enough.
- Restoring the data alone into a finished schema fails on `outside_editions`, and whoever came by a login signs in again. A full dump keeps every edition.
- **What the column on a key does not name** (hk-r12-1, read and not tried): a passkey that somebody added while they were in by the login, and a key made later with that passkey. Whoever turns a login off is told of both, or the ticket says why not.

From the last reading of 40-1 (hk-r16-1, the same day):

- **What was let in is listed by agent, each with all its keys,** as soon as any key it has or had names the login, ended ones too. A key that another admin renews, or makes for that agent, names no login: a list that goes by keys would show the old one, somebody would end it, and the agent would go on with the new one.
- The page says that this is not all that was done meanwhile: whoever came by the login can have invited somebody, or made them an admin, and those sign in with means of their own. It leads to the log for that time.

## Part 4a, the console and the command: the pages, written before the code

Cut in two. **4a:** the command; in the console the list, one login, setting up, trying, off and removing. It turns none on: that comes once part 2b-3 is in. **4b:** one's own ways in, an account that is somebody else's taken off by an admin, removing a login that has people.

| Page | What it says first |
|---|---|
| A line in Settings, "Outside logins" | "None", "Google is on", or how many are set up and off |
| The list, beside | The state: "Nobody comes in by another login" or "People can come in with Google". Then each by name with On, Off or Not set up, then Add Google, Add GitHub, and under More "Any OpenID Connect" |
| Adding one | What that server learns, whose accounts could come, and that whoever runs it can come in as anybody who uses it. Google asks here for the company's domain or "everybody"; OpenID Connect for its address. Button: "Add it and get the return address" |
| One that has no client yet | The return address, to copy, with where it goes there. Then two fields: client ID and secret |
| One that was not tried since its last change | "Try it", in a tab of its own, with an account of yours |
| One that is off | That nobody can sign in with it, in the server's words, for as long as that is so |
| One that is on | "Turn off", which works at once. Beside it who is connected, who has nothing else, and the agents that it let in, each with a tick to end it |
| One by SAML | Its name, and that nothing here sets it up yet. Nothing to press (45i) |

On every one of OpenID Connect and the two made ready: what it is called and the claim that everybody must have are under Advanced, and a value that was set over the API is shown there and sent only when somebody changes it. Another client ID says before it is saved that nobody new comes in unless "everybody who comes" is said again.

**The command:** `hallkeep outside-login` `list`, `show`, `add`, `set`, `turn-off`, `let-in`, `remove`. The secret is read from a file or from standard input, never from the command line.

**What another admin saved meanwhile** (after the first reading): the claim and what it has to say are one field, and so are the domain at Google and "everybody", so that a change to either is shown as theirs beside mine. "Keep letting in everybody" goes along only while what is there still says so. The shared way of saving hands its `send` what the changes are held against, for whatever goes beside them.

## Part 4b, an account that was somebody else's, and removing a login with people: before the code

**One's own ways in are done** (part 2a): `/ways-in` names each connected account and takes it off. Taking one off ends the person's sign-ins to that organization's apps, as an admin's removal does, and the page says so.

**An account that was somebody else's.** The person's page gets "Accounts at outside logins", for whoever may change the organization: each by the login's name, since when, and whether the person has taken it off. Those taken off are shown too, since that is where a wrong one can hide: the row stays, and nobody else can connect the account.

- **"It was not theirs"** removes the row. The account belongs to nobody, and whoever it is connects it, signed in by their own means. What the login proved in their sessions ends, so whoever is signed in by it alone is asked to sign in again. Keys and agents that were made then go on; the page says so and leads to the log.
- **An owner's account is taken off by an owner.** Nobody does it to their own here: that is `/ways-in`.
- **Only somebody who belongs here.** Of whoever has ended the row stays, or they would come back as somebody new.
- An agent waits for a yes: it takes away a way in.

**Removing a login that has people.** It is off first, as now. It may then be removed with people connected: each account stays written down without its login (the table does that already), so whoever was ended is known again. The page says before the yes how many lose this way in, how many have no other, and how many agents it let in go on and can no longer be found by it, with the ticks to end those first.

## Result of part 4b

Built as written above, with these points.

- **The account is removed at `DELETE /people/{person}/outside-accounts/{account}`**, listed beside it with `GET`, and on the command line as `hallkeep outside-login accounts` and `remove-account`. The rows go by a policy of their own (0089), which holds only while the organization asks in that person's scope, so no sign-in and nobody's own page can delete one.
- **Whoever had signed in by it as that person is signed out:** their sessions that hold a proof by that login are ended, not only the proof.
- **A login that goes with people on it** waits for a yes when an agent asks, and the question says how many lose this way in. The log says it as before, without counts.
- **A login that is off offers its agents with ticks**, so they can be ended before it is removed (`turn-off` with `end_agents`, which an off one takes already).

Left as rows: nobody can look up which person holds an account at another server, so an admin looks on the person's page; keys and agents made in a session that came by a wrong account go on, and only the log shows them.

**After the first reading:**

- **Removing an account** also holds the person while it goes, so that whoever is halfway in by it stays out, and ends every sign-in of the person to an app, also one that would outlast signing out (ADR 0007): whoever came in by the account may be in them. Turning a login off needs none of this: a sign-in that only that login proved is refused from then on.
  - Of turning off, one limit: the app is told nothing at that moment. It hears at its next refresh or check, and an access token lives out its five minutes.
  - And the other: a sign-in that a passkey or a password proved as well goes on by that.
- **The log** names the login and the person, and keeps nothing of the account.
- **Either removal** is said in words where a person says yes to an agent, with the counts for a login, and waits for that yes also where agents need none.
- **Why an account has no login** is written down (0089): removed with its login, or taken off by the person. The page offers no removal of the first kind, since that row knows an ended person again.

## Part 4c, turning on: the pages, written before the code

| Page | What it says first |
|---|---|
| A login that is off and was tried | "Turn it on": which accounts count; who joins by it, in the server's words; that whoever runs that server can come in as anybody who is connected, owners too, and that nobody is asked for a second step who comes by it; how many are connected from before; what the sign-in rules become. Under that the button "Turn on Google" |
| The same while the rules ask for a second step | That it stays off until they ask for none, with the way there. No button |
| The same for an admin | All of it, and "Only an owner turns it on." |
| A login that is on | What can change: its name, and by an owner its secret |

The button is the yes: there is no second dialog over the same sentences. A sign-in that is not fresh is said by the server, with the way to sign in again. The page sends the version that it showed. **The command** `hallkeep outside-login turn-on ID --if-version N`: by a key it waits for an owner, as every agent's does.

## Part 6: Google and GitHub for the customers of an app

Before the code (2026-12-29), at an app called Notes, which Northwind makes:

- **Whose login:** Northwind's, with its client ID and secret. It opens a login that is on to the customers of one app, and closes it again. Only one whose kind is Google or GitHub: the database takes no other. An agent waits for a person's yes to it.
- **What they read:** the button "Go on with Google", below it "Your own Google account". At Google they agree to Northwind's client. Then one of these:
  - *known:* nothing, they are in Notes;
  - *not known:* "Notes does not know this Google account yet: robin@example.com", with "I sign in here already" and, where Notes takes people, "I am new here";
  - *known, and none of their organizations lets them in by it:* that, and the other ways to sign in.
- **New:** the page of signing up (41) with the address filled in, one letter, six digits, their name, and on that page which account signs them in from then on. They belong where Notes puts whoever signs up. The account goes in with them in one step, or nobody signs up.
- **Known here:** they sign in once with means of their own, and press "Connect" on the page that names both sides.
- **Which customer takes them:** a login proves something to one organization. So the customer that the app named, else the one that they opened Notes through last, else the one that they belong to longest, of those that take it. For another they press the button once more.
- **A customer takes it by its own rules,** as a method of its own, `outside_login_of_app`, and not as `outside_login`: a customer that has all come by its own server would otherwise take Google too without a word. Customers that are made while the login is open to them begin with it, the others add it, and each takes it out. It is never the only way in, and never takes the place of a second step.
- **Known for the login:** one account at one login is one person at all customers of its apps, whoever let them in. Another organization's Google knows nothing of it.
- **The walls:** no customer reads anything of the login but that it is Google and that it stands. Northwind reads nobody who comes by it, nor that anybody did. Turned off, changed or closed, all that it proved at every customer is gone at that moment, and nobody at the customer has to do anything. An organization that Notes was only opened to, and not made for, takes nothing from it.
- **A maker with a site of its own on the same client:** state, nonce and PKCE can all be carried over to it. What stops that is one check where the code is handed in: that its return address is the one that the code was given out for. That is Google's and GitHub's to make, and their pages do not promise it (read 2026-12-29). Google asks for "one of the redirect URIs listed for your project", GitHub the same of a GitHub App, and of an OAuth app it says "We can use this to match against the URI originally provided". Where a server does no more than that, whoever makes the app can hand in here, in a browser of their own, a code that somebody of a customer got on the maker's other site, and is that person here. **So a login is opened to customers only when its kind was tried:** the list is `KnownServer::TRIED`, and it is empty. Until then `PUT .../customers-of/{app}` says `outside_login_kind_not_tried`, and that each customer can add a login of its own.

### Result of part 6

Built 2026-12-29: migration 0064, 1,538 lines without tests. It is as written above, and:

- **Opening** is `PUT` and `DELETE /outside-logins/{outside_login}/customers-of/{app}`, for whoever may change the organization. An agent and a key that is for named apps alone do neither by themselves. There is no page in the console and no command for it. The console shows the method where a customer's rules have it, and does not add it.
- **An account that is known where the customer does not take it** gets a page that says so, and no session. When the app named a customer, what the account says at Northwind itself is not even looked at.
- **Signing up with an account:** it waits in the browser that it came to, and only its number goes along in the address. Whoever types digits for an address that is known here is signed in by them, and then asked on the account's page whether it is theirs.
- **Where each makes an organization of their own** (41), it takes the login from its first moment, and the account goes in with its owner. Whoever goes into one that has invited them instead brings the account only where that one takes it. Where it does not, the last page no longer says that the account signs them in.
- **Connected where the page said:** the page's organization goes back with the button. When the account would count at another one by then, or at none, nothing is connected and the page is shown again.
- **A customer that turns its own login off** and is left with the app's alone gets the usual ways beside it: whoever makes the app can close that one.
- **Taken off** by its person or by a recovery, an account stays theirs and lets nobody in, so nobody comes by it as somebody new. No admin can free it. So whoever holds somebody else's account there for a minute can connect it, take it off, and keep it from its owner at the customers of this app.
- **Removed** it is only once it is closed to the customers of every app: what their people connected goes with it for good, and the no says so. That is said whether there are any or not. One that was closed just before is removed at once by a person, who has to have signed in lately, as for every such change. An agent waits, for each login at Google or GitHub, also where agents need no yes, and the question says that customers' accounts go with it, beside how many here lose this way in (part 4b): Hallkeep does not tell which of them was open once.
- **Closed and opened again,** what the login proved before counts again, in sessions that have not ended.
- **Kept:** the account's number there, whose it is, at which customer it was connected and when. No address. When that customer is removed for good, the row goes with it, and the person connects the account again at another one.
- **The sign-in page's cost:** the walls look up once for each page which logins are open to somebody, and the page asks it only for an app. Looked up for each row, one page read 9 million rows in the test that counts them.

Left out:

- a page and a command to open a login, and the way for a customer to add it in the console: until then the API does both;
- taking an invitation by an account there: the invitation page does not show the button, and the account is connected after joining;
- several customers proven by one coming back: each other one takes one more press;
- how many customers' people come by it, or whether anybody does: Northwind is not told. The question before a yes to closing the login says so; the one before turning it off does not yet;
- the address of the account on the person's own page: it is named by the server and the place;
- the trial below, with Google and GitHub themselves: the walks go through a made-up server in Google's place;
- whoever was ended at the maker's organization and at a customer, and has one account at both, reads of the maker's alone when the app names no customer.

### Parts 5 and 6 together

**A customer that has everybody come through a login of its own** means its own. The app's login at Google or GitHub goes with every other way when the rule is turned on, the page says so above the button, and it cannot stand beside the rule: rules that take the two alone are refused, also where there is no owner yet. Whoever came by the app's login has not come by the customer's own: that turns no rule on, is counted as somebody who still has to, and opens nothing from then on, in a session from before either. An owner by it is not one who gets in while the customer's own login is away. When the last login of the customer's own is turned off, the usual ways come back, though the app's is open still.

**A sign-in at Google or GitHub is never a new one,** at a customer as at an organization of its own. Where an app asks for one there is no button, and the page says why without saying whose login it is.

### The trial of the return address

For one person with an account at Google or GitHub, about five minutes each. The question: does the server hand anything out for a code that comes with another return address than the one that it was given out for, when both are registered? Nothing has to run at these addresses. The browser says that it cannot open the page, and the code stands in its address bar, behind `code=` and up to the next `&`. A code counts once and for a few minutes, so take a new one for each step. The secret goes into the terminal alone.

**Google**

1. In the Google Cloud console make an OAuth client ID of the type "Web application", with two "Authorized redirect URIs": `http://localhost:8765/one` and `http://localhost:8765/two`.
2. Open `https://accounts.google.com/o/oauth2/v2/auth?response_type=code&scope=openid&client_id=ID&redirect_uri=http://localhost:8765/one`, say yes, and copy the code.
3. The same address first, to see that all else is right. The answer has to have an `id_token`:
   `curl -s https://oauth2.googleapis.com/token -d grant_type=authorization_code -d client_id=ID -d client_secret=SECRET -d redirect_uri=http://localhost:8765/one -d code=CODE`
4. Step 2 again for a new code, and step 3 with `/two` in place of `/one`.

**GitHub**

1. In the developer settings make an OAuth app with two callback URLs, `https://one.invalid/back` and `https://two.invalid/back`, and wildcard matching off for both.
2. Open `https://github.com/login/oauth/authorize?client_id=ID&redirect_uri=https://one.invalid/back`, say yes, and copy the code.
3. The same address first. The answer has to have an `access_token`:
   `curl -s -H 'Accept: application/json' https://github.com/login/oauth/access_token -d client_id=ID -d client_secret=SECRET -d redirect_uri=https://one.invalid/back -d code=CODE`
4. Step 2 again for a new code, and step 3 with `two.invalid` in place of `one.invalid`.
5. All of it once more with a GitHub App in place of the OAuth app. Hallkeep cannot tell which of them a client ID is of, so GitHub passes only when both do.

**What it says:** an error in step 4, after step 3 went well, and the server compares. Its kind goes into `KnownServer::TRIED`, with the day and the error here. A token in step 4, and the kind stays out of the list for good. Afterwards delete the client, and with it the secret.

## Result of part 7, in a configuration file

Built 2026-12-29 from 720406496, with no migration. `[outside_logins."Google"]` sets one up, for all four kinds, and `hallkeep export` writes out those there are.

- **By its title**, or by its id where two have one title. Another title is `renamed_from`.
- **No secret,** and no `{ variable = ... }` for one either: Hallkeep has to keep it whole, so a file is no place to send it by. `client_secret` is refused without being repeated, with the command that gives it.
- **`enabled = true` turns none on.** For one that is off or new it is refused, with the page where an owner does it. For one that is on it changes nothing. `enabled = false` is done at once by an admin, and by an agent with a person's yes.
- **One that is on keeps its settings,** but for the title, unless the same file turns it off. What then counts as not tried, and that another client ID can call the same person otherwise, is a note of the plan.
- **Removing** takes only what this file set before, with `--allow-remove`. One that is on is turned off and removed by one plan, which says each.
- **Whoever loses their way in** is told by the login's name, with the way to see who that is. A plan names none of the people. The page of an agent's yes has the counts, as for a change by hand.
- **The rules go along.** With the last login that is on, `outside_login` leaves the ways to sign in, and the plan says so. A file whose rules do not fit the logins that are on is refused in the plan.
- **Another title given by hand** does not make a login a new one: where this file set one of the same kind, at no other server, that it does not name now, the plan is refused and names the title of now. It may also have been left out, so the refusal says first how both stay. The warning at the change by hand says so.
- **An export put in again changes nothing,** also with a certificate that has ended since.

**With parts 5 and 6:**

- **Rules by which nothing of a person's own opens anything** are refused in the plan, with the code that they have by hand: `outside_login` alone, and `outside_login_of_app` with nothing or only the other beside it. Where an owner set the first, a file leaves it.
- **Turning a login off is refused in the plan when no owner gets in without it,** as by hand. Otherwise it is done, also where everybody has to come through it: that is the way back when the other server is away. Whoever may only read is not told, since it says what an owner has to sign in with.
- **One that is open to customers is not removed,** unless its app goes in the same plan.
- **Left out of files:** which owners come in with a passkey as well (`owners_with_passkey`), since whoever names them shows that they get in; opening a login to the customers of an app, since it says who comes in at other organizations; closing it, as opening it.

**Known only when it is applied:** that somebody is connected to a login by SAML whose certificates or address change, and that no owner would be left where the same file makes somebody an owner. The plan is refused then with the reason, and nothing is done.

**Not in a file:** that one was tried, who is connected, and the agents that go with turning one off by hand.
