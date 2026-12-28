# 44. Outside logins: Google, GitHub, any OpenID Connect

**Outcome:** people come in with a login they have, and it proves exactly what it proves and no more.

**Read:** ADRs 0002, 0007; RFC 9700; `docs/research/architecture-from-rivals.md` section 4.

**Owns:** `crates/outside`, its modules in `signin`, `store`, `api`, `console`; refusals R11, R12, R22.

## Build

- **An outside login belongs to one organization,** or to an app for its sign-ups. Google and GitHub ready made; any other by its address, its document read by the client of 31 and checked (issuer, addresses, algorithms).
- **Matched on their issuer and subject alone.** An address, even one they say is verified, links nothing by itself: someone who is here already proves that they are, once, and then it is linked. An organization's own login may bring in people of a domain that it has proven (42), as members of that organization only.
- **State, nonce, PKCE, `iss`, audience, the browser that began it:** each is checked, each has a test that swaps it. Finishing in another browser is refused. Their tokens are used once and not kept.
- **Whoever was ended there is not brought back by it.** Joining by a login asks what signing up asks (`takes_in` in `customers.rs`), and looks beside the address at the subject as well: another address at the same login is the same person. Test: ended, their address changed at the other server, and back.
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
