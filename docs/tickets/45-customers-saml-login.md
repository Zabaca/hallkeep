# 45. A customer's own SAML login

**Outcome:** a large customer's people sign in to an app through their own company's SAML server. This is where login servers have been broken most often.

**Read:** ADR 0009, results of 32 and 44, `docs/research/proving-it.md` section 2.

**Owns:** `crates/saml`'s receiving side, its modules; new rows in `docs/refusals.md`; an ADR.

## Build

- **First the decision, by trying it** as ticket 30 did: `samael` as it stands then, `xmlsec1` in a process of its own that has no network and no files, or both having to agree. An ADR with the numbers. If none is good enough, this ticket ends there and says so to the owner.
- **What is accepted:** one assertion, signed, by the certificate that an admin gave and never one from the message; what is read is what was signed, the very same bytes; audience, address, times, an answer to a request that this browser made (starting from their side is off, and its risk is named where it is switched on); each assertion once.
- Matching, linking and what it proves are 44's, unchanged.
- **Refused, each with a test:** the eight known ways of wrapping a signature, comments in a name, two assertions, an unsigned one beside a signed one, SHA-1, another customer's certificate, an old one, replays, DOCTYPE, too large, an encrypted one.
- Two reviewers and an attacker (50) before it can be switched on, and "new, not audited" beside the switch until an audit.

## Done when

Whole sign-ins from Keycloak, SimpleSAMLphp and authentik as the customer's server. A fuzz run of eight hours finds nothing. A set of hostile answers, kept in the repository, is refused one by one with the right reason.

## Result of 45a, the decision

[ADR 0010](../adr/0010-samael-reads-a-customers-signed-saml.md): `samael` `=0.1.0` reads, `xmlsec1` judges it in CI and does not run in the program. Good enough to build with; the switch still waits for the two reviewers and 50. The numbers are in [the research](../research/reading-signed-xml.md).

- **The answers are there:** `tests/saml/hostile` (98 to refuse, 7 to take, made by `make.py`) and `tests/saml/sent` (8 from Keycloak, SimpleSAMLphp and authentik). Each has a `cases.json` with what a judge has to go by. No test uses them yet; that is the building's first step.
- **What the building must not forget:** `samael` passes over everything that nobody signed. The second look at the whole answer, which may only refuse, is ours, and so is taking each assertion once. No value from that look is used: that is what holds, not the look.
- **The browser:** the cookie stays `Lax`. The POST is checked, the answer that holds is kept briefly under a random value, a 303 leads to a page of ours, and the request is compared there. The ADR has the steps.
- **The weekly job** that reads `samael`'s open issues, and when this login is switched off for one, is in the ADR too.

**More to refuse, each with a test:**

- After the 303: no cookie; a cookie that names another request; the address with the random value opened in another browser; the same address a second time. The value alone signs nobody in.
- Rubbish or a refused answer sent to the address leaves the waiting sign-in as it was, and a second tab does not end the first one's.
- A name that is empty or not plain: no `NameID`, an `EncryptedID`, an empty one, only spaces, spaces or line breaks around it, a zero-width character in it.
- A name of the kind `transient`, which is another one each time.
- A name over the longest length. One of 250 KB came through `samael`.
- The attribute that holds the address, given twice. `samael`'s `attribute()` takes the first.
- RSA-PSS. EC keys work, and so do two certificates at once.

**To settle in words:**

- **A certificate past its date is taken by `samael`,** so ours says what happens then: the owner of the login is warned long before, and whether it goes on after that day is a rule in words, here and beside the switch.
- An answer that nobody asked for names no request, so it cannot pass the comparison after the 303. Whoever builds "starting from their side" says what stands in its place, or leaves it out.

## Result of 45b, the reading alone

Built 2026-12-29: `outside` in `crates/saml`, with nothing that calls it yet. Its page (`src/outside.rs`) has the steps and what whoever uses it has to hold. No route, table, page or switch.

**What the rest of 45 has to know**

| | |
|---|---|
| Which request | `Returned::read` takes the posted text and checks all but one thing. `asked()` then names the request, read from the signed part, so a stranger's rubbish never reaches the database. `of(&begun)` gives the `Said`, and takes only the sign-in that was kept: `Login::begin` makes a `Begun`, with the id for the request, and nothing else does but reading a kept one |
| Keeping it for the 303 | Nothing but a checked answer makes a `Said`, so it cannot be stored. Keep the posted text sealed and read it again with the time at which it came |
| Once | The login and `Said::assertion` until `Said::remember_until`: six minutes and a second after it was issued at most, whatever end the answer gives itself |
| The login | Our id and our address are different for each login. `Said::who` names the login, so two organizations that use one server never share a person |
| A certificate past its last day | It goes on counting. SAML uses one only to carry a key, and what counts is whether an admin still trusts that. `Certificate::ends` is for the warning long before, and beside the switch stand the words "Sign-ins go on after this day. Remove the certificate when the other server has a new one" |
| The page for an admin | Say that a NameID which is an email address goes to somebody else with the address |

**Conditions, from its two readers**

- **Somebody is known by the login as well,** never by the issuer and the name alone. The issuer is a text that an admin types beside a certificate of their choice.
- **Whoever changes the issuer or a certificate of a login** can sign in as everybody who is connected through it, so that needs a role that reaches all of them.
- **A limit on how many answers are read at once.** A hundred of the worst together took 1.2 to 1.5 seconds and 327 to 622 MiB.
- **The database compares names letter for letter,** as the crate does.
- **The format of a name is not given out,** so `robin` as an email address and `robin` as a persistent name are one person.

**Decided here**

- **The certificates each stand alone.** Of several in one entry `samael` drops those that may sign others, and SimpleSAMLphp's may.
- **A name that carries a qualifier of another server or another app is refused.** Two people can have one name in two places, and only the qualifier says so.
- **An address given twice is refused** also when one attribute holds two values.
- **What nobody signed may leave things out.** An answer around the signed assertion that names no address, issuer or request is taken, and one that names others is refused.
- **A "no" that nobody signed is told as a "no".** Many servers do not sign it, and it is no fault of the certificate.

**What `cases.json` says and what we say first.** `refuses` is as it was. `says` is new, and differs in 14, and in the real one that SimpleSAMLphp sends as it comes:

| Case | Written before | We say | Why that is true as well |
|---|---|---|---|
| `wrapped-3` | signature | one-assertion | The one that is read is signed well. There is another one |
| `in-advice`, `signature-under-xml-xmlns` | form | signature | Nobody signed the one that stands where it is read |
| `two-signed` | one-assertion | signature | There is no one signature over what the answer says. Our words name the one assertion that has to be there |
| `two-references` | form | signature | A signature has to be over one thing, and this one is over two |
| `another-namespace`, `another-root` | form | signature | What is signed stands in something that is no SAML answer, and nobody signed that |
| `covers-another-site`, `covers-a-file` | signature | algorithm | The list of steps is not one that we take, so nothing is looked up |
| `name-left-out`, `a-program-in-it` | form | algorithm | A rule or a program in the signature is a way of signing that we do not take |
| `void-digest`, `void-signature` | signature | form | A namespace that is no whole address |
| `no-name` | form | name | It is the name that is empty |
| `simplesamlphp-default` | takes | name | Its name is `transient`, another one each time. It has to be set to one that stays |

"certificate" and "signature" are one refusal of ours: telling them apart would ask the certificate in the message.

**A reader tried it with 312 answers of their own,** made and signed by three scripts of theirs, and with four million that a program put together at random from 20 honest ones. Of those 510,688 were taken, and nothing came out of any that was not signed.

**Signatures that name prefixes are taken** (`InclusiveNamespaces`, as OpenSAML and Shibboleth write them): at the reference, at the list of what is signed, at both, for a prefix that is declared outside of the assertion, and for the default namespace. `xmlsec1` takes the five that were made for it. No server in `tests/saml/sent` writes one, so none of a real server is there. The one of the reader's that was refused was made wrong, and `xmlsec1` refuses it too: its list named the default namespace, and its digest was over the text without it.

**Not taken, and honest servers that it meets:** one that signs over the inclusive form of XML, which the refusal names, and an answer in which any attribute holds XML in place of text, such as Shibboleth's `eduPersonTargetedID`. The library reads no such value. The refusal says to leave it out.

**Left:** everything under "What is accepted" that needs a database or a browser, the weekly job, the eight-hour run, and the night run of the fuzzers, which the repository does not have yet for any target.

## Result of 45c, the crate's other half

Built 2026-12-29: `Login::begin`, `outside::Ours` and `outside::Theirs` in `crates/saml`. Nothing calls them yet.

| What 45d and 45e have to know | |
|---|---|
| The request | `login.begin(now, again)` gives two things at once: the `Begun` to keep, and the whole address to send the browser to. `again` is "Use another account" |
| The address where people sign in | `SetUp::sign_in`. Only `https://`, at most 1,024 bytes, with a query of its own if it has one, but no `SAMLRequest`, `RelayState` or the like in it and no `;`. An address with letters outside of ASCII has to be typed in the form that begins with `xn--` |
| Our metadata | `Ours { id, back_to }.write()`, without a `Login`, since their side often comes later. It has no key and no end, says that we sign no request and want the assertion signed, and names `persistent` as the only kind of name. That is a hint to the server: the request itself asks for none |
| Their metadata | `Theirs::read` gives the id, the first address by redirect and each certificate that signs, all fit for a `SetUp`, or a `NotRead`, whose sentence can stand on the page as it is. It reads the list of a file as well, when one login server is in it |
| Nothing shows whose file it is | A signature on it is not checked and its last day is passed over. What protects is that somebody looks at the address before it is saved |

**Decided here**

- **One certificate that is no good refuses the file,** as with the metadata of apps. Leaving it out would let an admin believe that all are there.
- **A file without a certificate, or with only a POST address, is refused whole,** and the admin types the three. Nothing half read is handed out.
- **`WantAuthnRequestsSigned` is passed over.** By memory Keycloak says it of itself also where it takes unsigned ones, so a warning would often be false. It was not looked up. A server that means it shows its own error at the try.

**Tried:** the public metadata of Entra ID, SSOCircle and MockSAML, read whole; they are not in the repository. The new target `saml_their_metadata` for nine minutes on a Mac, 11 million runs from those three and one of ours: nothing found. No server was asked to take our request or our metadata: that is 45f's.

## Result of 45d, set up by the API

Built 2026-12-29. A login of the kind `saml` can be added, filled in, listed, changed and removed by the API, and it stays off. Since 45e-1 an owner or an admin can try it.

| What 45e and 45g have to know | |
|---|---|
| Our side | `outside_saml_id` and `outside_saml_answers_at` in `core`. The metadata is at the id itself, without a sign-in and without a look into the database. It says the same of a login that does not exist |
| Their side | `OutsideKind::Saml(TheirSaml)`. The issuer can come later, once, and is one login's in the organization. `POST .../outside-logins/metadata` reads a file or a link and saves nothing |
| Certificates | A list of up to ten in `saml.certificates`, all that there are to be; one that is there is named by its fingerprint and stays as it was added. Each row has the hash of its public key (`key_hash`), and two with one key are a note on the login |
| Who set what | Written with each certificate and with the address, by membership or agent, and when, by the database. The API shows when and not yet who: that is the list of 45g-2. Since 45g-1 also on whose word an agent did it |
| The version | Goes up with every certificate that comes or goes, so a switch that names the version it was shown is refused when one did in between. The edition stays, so nobody is signed out |
| 0078 has for the walk | `saml_seen`, and three kinds of row in `outside_begun`: `saml_try`, `saml_sign_in`, and `saml_answer`, one for each of the others. No `state` finds them. Nothing writes them yet |

**Decided here**

- **While the login is on, or somebody is connected by it, the certificates and the address were changed by nobody.** Since 45g-1 an owner may.
- **A change holds the login's row**, for every kind of outside login, as the switch does.
- **A title is asked for.** The server has no name yet when our side is made, and "SAML" on a button tells nobody anything.
- **The address where people sign in goes through the rule for links** (`link_address`), so a host that a browser reads in another way than it is written is refused. An address of numbers that says what it is stands, since a server inside a company can have one. Its host stands by itself in the answers of the API, in the log and in what somebody says yes to.
- **The log keeps the address and the fingerprints** with each change, since they are all that is left of a login that was removed.

## Result of 45e-1, the try

Built 2026-12-29. An owner or an admin goes from the page of a login by SAML to their own server and comes back, and is shown who came, what kind of name, which certificate signed and which others never did. Nobody is signed in, connected or let in by it.

| What 45e-2 and 45g have to know | |
|---|---|
| The address for answers | `outside_saml::route_for_strangers` in `signin`, in front of `site::enter`: no cookie is read or set there. In this order: the network's share, whether anybody waits at the login, the form, a turn, the reading, the row |
| Where it goes on | To `/outside/answer/{value}` with an answer that holds, else to `/outside/saml/{login}/no?why=`. Both are behind `site::enter`. Nothing in the first is taken out until it is known that this browser and this person set off |
| In `core` and the store | `OutsideSaml`: `begin_saml_try`, `saml_waits`, `keep_saml_answer`, `saml_answer`, `take_saml_answer`. All look for a `saml_try` alone. A sign-in needs its own, so that a try never becomes one |
| Migration 0085 | An index of who waits at a login by SAML |
| `signin` uses the crate `saml` | It reads and begins there. What `saml-sign-in` does is the other way round, for apps |

**Decided here**

- **A try is taken out and its assertion written down in one transaction,** and that it was tried in the next. If the program ends in between, somebody tries once more.
- **The time of the post is kept to the second,** and both readings use that same time, so the clock alone never makes the second one say something else than the first.
- **A certificate that a change names by its fingerprint and that somebody took away meanwhile** refuses the change as too old, and does not come back by it.
- **An issuer with `{` in it is refused:** it is the one from a file for everybody, with a place to fill in.

**Not done, or not checked:** no real server was asked; that is 45f's. The page after a try does not say who added a certificate; that is the list of 45g-2.

## Result of 45e-2, the sign-in

Built 2026-12-29. Whoever goes on with a login by SAML comes back signed in for that one organization, connects an account, or reads what came of it, on 44's pages. Such a login still cannot be turned on but by SQL.

| What 45f to 45i have to know | |
|---|---|
| One walk from "who came" on | `coming::came_in` takes an account and what is known of it, whichever way the server speaks. `coming::not_in` says why nobody came in, `FaultOf` of which kind the fault is |
| An account | Has `by_saml` as a part of who it is, so a server that speaks both ways can call two people the same |
| In the audit log | A fault by SAML has `saml_` before its name, since the crates `outside` and `saml` call some of theirs the same. `api` uses `hallkeep-saml` to tell it in words |
| In the store | `begin_saml_sign_in`, `saml_begun` (read only). `saml_waits` and `keep_saml_answer` take a sign-in only while its login stands as it did when it was begun |

**Decided here**

- **Why an answer was refused is told in the browser that set off with its request, to whoever set off, and to nobody else.** Anybody can post an answer that is refused, and send an admin the address that says why; "turn encryption off" would then be a stranger's word on our page. The reason goes sealed in the address, for ten minutes, with the request that the answer named. An answer that names none is told only of the faults that ask for no change here: it cannot be read, or its times are wrong. Everybody else reads "One more step", where the login is on.
- **So where they were going is known again after a refusal,** other than section 1 says. Only of an answer that names no request is it lost.
- **An assertion is remembered for ten minutes at the least,** also when it counts for less: another answer with it can be kept already, and its browser can come back as late as the request waits.
- **A name of more than 255 bytes is refused** by the crate, before the store would.
- **A sign-in by SAML takes three of what a network may begin** (leaving, the answer, the way back or the refusal), where one by OpenID Connect takes one. Kept: a network has 1,000 at once and five more each second.

**Somebody new,** 44's part 3, goes the same way by SAML: tried with an invitation. With digits and "everybody" it was not tried by SAML; it is the same code from the account on.

**Measured, in a release build,** with answers of 192 KB that take the longest to refuse:

| | |
|---|---|
| An honest answer beside 0, 1, 4, 20 and 60 networks that post three at a time without end, on a Mac | at most 38, 172, 51, 164 and 503 ms; none of 25 was told to come again |
| Memory in a container of 256 MB, 60 networks, six kinds, 20 seconds each, 11,000 answers read | 96 MiB at most, 50 before; never ended or restarted. **Beside sign-ins by password up to 246 MiB,** as a reader measured afterwards |
| One such answer | 18 ms of a processor, the worst kind |

Each network has one place in the line, so the wait grows with the networks. Somebody waits 3 seconds, and is told then that many are signing in. **A reader saw that from 110 networks on;** the 350 that stood here were reckoned from the speed alone. Since 45g the line goes by the site, which for IPv6 is a /48.

**Not done, or not checked:** no real server and no real browser; that is 45f's.

## Result of 45f-1, real servers and the guide

Built 2026-12-29. Somebody signs in from a real Keycloak, SimpleSAMLphp and authentik, in a real browser, with each set up as [docs/saml-login](../saml-login/README.md) says. The nights are cut off as 45f-2, below.

| What is here | |
|---|---|
| The walk in three browsers | `tests/browser/journeys/outside-saml.spec.ts`, over https, from another site and from one under our own domain: the try, a refusal, a stranger's page, the sign-in |
| Real servers | `scripts/test-saml-servers`, by hand or as the last part of `scripts/test-saml`; `tests/browser/saml-servers` |
| The guide | [docs/saml-login](../saml-login/README.md), one page with a part for each of seven servers, in place of a page for each: the steps are the same for all of them |
| The words of the API | A login says which of three things is missing, then that nobody tried it |

**What the three did**

| Server | As it comes, once it has our metadata | What an admin has to do |
|---|---|---|
| Keycloak 26.8.4 | It turns people away ("Invalid requester"): it wants signed requests from whatever is imported, though our metadata says that we do not sign | Turn "Client signature required" off. Then the name is a persistent one |
| SimpleSAMLphp 2.5.6 | A new name at each sign-in, though our metadata asks for one that stays. Refused, and the page says what to set | A persistent name, two settings |
| authentik 2026.11.1 | It works, with a persistent name | Nothing |

- Keycloak's new key is refused until its certificate is here, then taken. Its encrypted answer is refused with what to turn off, and a name that is an address is taken with the sentence of section 8.
- authentik's three ways of signing all work. Its tile ends at "One more step", and one press later somebody is in without typing anything.
- A persistent name of SimpleSAMLphp has a qualifier with our ID in it, which no real answer had before: it is in `tests/saml/sent` as the ninth.

**Known now, which the paper did not know:** Entra ID gives the kind of name that its admin set when a request names none (Microsoft's page on claims). Its metadata without `?appid=` is the whole directory's.

**Not done, or not checked**

- Nobody has signed in from Entra ID, Okta, Google or AD FS. The guide says so beside each.
- A certificate that changes while the login is on, at a real server. The program lets it change since 45g-1.
- `ForceAuthn` at a real server, and one Keycloak realm by OpenID Connect and by SAML at once.
- The new scripts have run on a Mac only. The time limit of the job `saml` went from 30 to 45 minutes unmeasured.

**45f-2** is below. The weekly job on `samael`'s issues and the one try of Shibboleth are rows of their own in [later.md](../later.md).

## Result of 45g-1, a certificate that changes while people come in

Built 2026-12-29, migration 0079. 45g grew past 1,500 lines, so it is two parts. **45g-2 is the list that whoever turns a login on is shown,** with who set each certificate and the address, and the owner's own try. Nothing can be turned on before it.

| | |
|---|---|
| A new certificate, or another address to sign in at | An owner who has just signed in, or an agent with an owner's yes, while the login is on or somebody is connected. A new certificate signs nobody out. After another address, everybody who came by the login signs in again |
| One that goes | An owner or an admin, with `saml.taken_because`. `replaced` ends nothing. `key_may_be_known` takes each certificate with that key and gives the login a new edition, so everybody who came by it signs in again. No answer that it signed counts from then on, one that waits neither. After `replaced`, an account that it brought just before, and that waits on the page that connects it, can still be connected |
| Refused while it is on | A change of the certificates that does not say which version was read, so that nobody takes one out that they never saw. One after which no owner would come in: when nobody came in by a certificate that stays, and no owner tried it |
| The last one | Stays while the login is on: turning it off is quicker |
| The attributes for address and name | May change while it is on: nobody is known by them |
| 60 days before the last one ends | A note on the login, `certificate_ends`, and a sentence on Home for whoever may change it. It has no link: the page is 45i's |
| After a try | The page names each certificate that did not sign it, when it last signed and in whose try, and which one has the key of the one that did |
| The log | By which certificate somebody came (`outside_login_connected`, `outside_login_used`), why one went, and whether anybody was connected |

**Decided here**

- **One goes past the changes that wait,** as whatever takes something away.
- **A new certificate with a key that is said to be known is refused** in the same change.
- **A change leaves the login on** and takes away that it was tried, so whoever turns it on the next time tries it again.
- **Each site has one place in the line** (a /48 of IPv6), where each network had one.

**Not done, or not checked**

- ~~That a key was known to somebody is not kept.~~ It is since migration 0096: the fingerprint of the key and nothing more, for the whole organization. No login of it takes a certificate with that key anew. One that has such a certificate already keeps it, and the note after the removal names it. Metadata that still names one has it marked `key_may_be_known`, and the console and the command leave it out and take the others.
- How long an answer takes beside a flood was not measured again after the last of these.
- No real server changed its certificate against this.

## Result of 45g-2, what whoever turns it on is shown

Built 2026-12-29, without a migration. The database still keeps such a login off, and says so once all else is right.

| What 45h and 45i have to know | |
|---|---|
| The list | `saml` of a login has who set the address and each certificate, on whose word an agent did, when, whether that was since it was last on (`is_new`), and what the last try shows of each certificate (`in_last_try`: `signed`, `same_key`, `nothing`). `people` has the address of whoever is named, what they were called in the last 30 days, and which one is you |
| Turning it on | Takes the version that was read, an owner who made the last try themselves, and in `kept_certificates` each certificate that the try shows nothing of. Nothing is filled in for them: the form of 45i ticks none beforehand |
| Refused | `outside_login_tried_by_another`, `outside_login_certificate_doubted`, or `version_old`. The last two say the list as it is now |
| An agent | Names the same, and waits for an owner. The last try has to be by somebody who is an owner now. The page of the yes has the list, what the try shows nothing of first, and the yes is for that list: another try, name or certificate, and it is asked for anew |
| 45h | Drops the trigger, and with it `OutsideLoginFailure::OnlyToTry`, `stays_off` in the store and the note `only_to_try`. The guide gets its last step: try it last yourself, read the list, turn it on |

**Decided here**

- **When a certificate last signed shows nothing for it,** since whoever put a false one there can sign with it in a try of their own. Only the last try counts, and whose it was.
- **One with the key of the certificate that signed needs no word,** since whoever has that key is that server.
- **`CA:TRUE` is said and refuses nothing.** Many servers say it of their own certificate.

**Not done, or not checked:** nobody has read the list on a page yet but on that of a yes. What the log has of a switch is the certificates by their fingerprints, and not which of them were kept with a word.

## Result of 45f-2, the nights alone

Built 2026-12-29: what section 7 asks for, but for the eight hours themselves. Nobody has run them yet.

Somebody starts them by hand, for the end of a day, once what they are to count for is on `main`:

```sh
gh workflow run fuzz.yml -R Zabaca/hallkeep --ref main -f targets="saml_answer saml_signed saml_their_metadata"
```

- **Four rounds of two hours, a machine for each target.** A round begins with the inputs that the last one kept. More than four names are refused. All rounds are one run at one commit, and its summary says for which state of `crates/saml` and of the lock file it counts.
- **Never beside the mutants** (`scripts/turn`). A round waits until no run of theirs is under way. They wait for the round that is, and then go first. Such a run does not count as the usual night, which comes after it.
- **What a target took is counted,** without what it was given to begin with. One that took nothing is red, in a usual night too. A round that finds something is red whatever the next ones do, and so is a round that is missing.
- **`saml_signed`.** Its lines say what the server signs, and what whoever carries the answer puts in the place of what: a forged assertion, the signed one again, its signature, a comment inside a name. Either the assertion is signed, or all of the answer. The name, the IDs, the address and the kind of name have to come out letter for letter, and nothing may come out that was signed for another app or address, or is too old.
- What is found is sealed by the same steps as in a usual night.
- **All that 45g and 45h need of `crates/saml` is in already,** so that the eight hours count for what will be switched on: a certificate says whether it is an authority's (`CA:TRUE`).

**Tried on a Mac:** four rounds of 20 seconds each, with the real fuzzer.

| Target | Tried | Of those taken | Found |
|---|---|---|---|
| `saml_answer` | 305,231 | 253 | Nothing |
| `saml_signed` | 51,731 | 17,761 | Nothing |
| `saml_their_metadata` | 1,401,252 | 3,103 | Nothing |

`saml_signed` ran for eight minutes besides: 292,308 answers, 99,308 of them taken, nothing found, and its memory stayed under 500 MB. With a reader put in on purpose that takes the name from the document as it came, it found the fault after 18 seconds, from one honest answer. Each line of the scripts that decides was broken by hand, ten of them, and `scripts/test-fuzz-night` noticed each.

**Not done, or not checked**

- The workflow has not run on GitHub. `actionlint` takes it.
- **The bytes of a few hundred that were taken, against `xmlsec1`:** by hand after the eight hours, with `scripts/compare-saml-nights`. Whoever has the key opens what the run kept, and the script writes down each answer that is taken, mixes more out of those, and wants 300 at least. After fourteen minutes of the fuzzer on a Mac it had 332, and `xmlsec1` had hashed the very bytes of each.
- What `saml_signed` makes up is text. It signs no assertion with two names or a second statement in it.

## Result of 45i, the console's form and the command

Built 2026-12-29. A company's own server is set up, looked at, changed, tried and removed in the console and by `hallkeep outside-login`, and its certificates come and go there. Nothing turns it on, and both say so.

| | |
|---|---|
| Adding | It asks for what stands on the button, and then shows our values: each login has an ID of its own, so there is none before there is the login. Theirs is read from their metadata, which stands there in sentences before it is saved, or typed |
| Certificates | Each with when it last signed and until when. One more, and one taken away with why. A change is held to the version that was read, so that a list from before takes nothing out |
| By command | `read` shows what metadata says and saves nothing. `set --metadata-file` saves it. `add-certificate` and `remove-certificate` make the list from the login as they read it |
| Home | The sentence about a certificate that ends leads to the login's page |

**Not done, or not checked:** no real server was set up from the console; the page of somebody who is no owner, while somebody is connected, was not walked in a browser (the API refuses them there). Who set each certificate and the address is 45g-2's list, which the console shows since 45h.

## Result of 45h, the switch

Built 2026-12-30, migration 0080. An owner turns a login by SAML on, in the console or over the API, and an agent asks for it. The trigger that kept these logins off is gone; what holds every kind (0083) holds them now.

| | |
|---|---|
| Who | An owner who signed in within 15 minutes by something of their own, and who made the last try. An agent waits for an owner's yes, and the last try has to be by somebody who is an owner now |
| Read before | "New, not audited", each certificate and the address where people sign in, in full, with who set it, their address, whether they left since (`left_at` of `saml.people`), when, on whose word, and what the try shows of it. In the console above the button, by command in `show`, over the API in `saml`, for an agent's yes on its page |
| Said | `kept_certificates` for each that the try shows nothing of. `names_are_addresses` where the server called whoever tried it by an email address, without which it is refused (`outside_login_names_are_addresses`). Nothing is ticked beforehand, and what was ticked counts for the version that was read |
| Owners who can still come in | Another login counts only if a certificate of it has signed, and one that stays only if it signed after the one that goes, unless the key may be known. An owner who is disabled counts for nothing |
| New in the API | `last_try.name_is_address`; `same_key_as` of a certificate, the others with its key, and `signs_people_in`: somebody came in by it when it last signed, or an owner tried it then |
| Gone | `OutsideLoginFailure::OnlyToTry`, the note `only_to_try`, and the console's sentence that it cannot be done |

**Decided here**

- **A login that is on says "not audited" no more.** The sentence is for whoever is about to turn it on.
- **A try from before 0080 counts for nothing:** what the name was is not known of it, so it is made again.
- **No configuration file says whom a login in use believes.** A file adds a login by SAML, sets one up that nobody uses yet, gives it another title or other names of attributes, and removes it. While it is on or somebody is connected, its certificates and the address where people sign in are an owner's word by hand, so a plan that changes them is refused with that reason. A file that turns one off or removes it is held by the same rule for the owners who can still come in.
- **The column says what the last name was, and no more.** A server that calls some people by an address and others not shows only what whoever tried it was called.

**A trial, for whoever attacks it.** Each of these has everything of its own, listens on this machine only and is gone afterwards. They need what `scripts/check` needs, and Docker.

| What | How |
|---|---|
| Answers of your own against the real routes and the real database, in under a second each | `Saml::start()` in `crates/hallkeep/src/outside_saml_try.rs` is an organization with such a login, whose keys you hold. `goes` sets off, `says` is what an honest server answers, `signed` signs it, `posts` sends whatever you make of it. Put a test beside those there, and run it: `cargo test -p hallkeep --bin hallkeep outside_saml`. Whole sign-ins are in `outside_saml_coming.rs` |
| A browser, over https and between two sites | `scripts/test-browser -c journeys.config.ts outside-saml`. The login server is the function `answer` in `tests/browser/journeys/outside-saml.spec.ts`: change what it says. With `await owner.pause()` at the place that you want, and `--headed --project chromium` behind, it stands still with an owner signed in, and `around.api` asks the API with an owner's key |
| Real login servers | `scripts/test-saml-servers keycloak`, or `simplesamlphp`, or `authentik`. `SAML_ANSWERS=FOLDER` keeps what they send, signed and whole |
| The setting up, the switch and the yes, without anybody coming in | `scripts/demo` is a program on http://localhost:8480, with a link for the owner and a key for an agent. The steps are in [the guide](../saml-login/README.md). `scripts/demo end` ends it |
| Answers that are refused already | `tests/saml/hostile`, with `cases.json` |

**Not done, or not checked:** nobody has turned one on that leads to Entra ID, Okta, Google or AD FS. The page of a yes has all of its certificates in one paragraph. What the log has of a switch does not say which certificates were kept with a word, nor that names were addresses.

## On paper (2026-12-29), agreed

Agreed in its parts, with the answers of section 10 and three conditions, which stand in sections 4, 7 and 8. By reading alone: nothing here is built, tried or measured. "Northwind" is the organization whose login it is, "theirs" is its own server. A SAML login is one more kind of outside login, and 44's words, pages and rules hold for it wherever this says nothing else.

**Five things carry it**

1. **From "who came" on, everything is 44's.** A SAML answer ends as an issuer, a name and claims, and the pages of 2a take those as values.
2. **The answer comes without our cookie, so the address that takes it signs nobody in,** sets no cookie, ends nothing that waits, and reads nothing while nobody waits at that login.
3. **Whoever chooses the certificate can be anybody who is connected, now or later.** So as soon as the login is on or somebody is connected, only an owner changes it, and whoever turns it on sees who set each one.
4. **A certificate changes while people work.** With OpenID Connect the server's keys come by themselves; here somebody carries them over. It must cost nobody a sign-in, or it will be put off until it breaks.
5. **It cannot be turned on until it was attacked.** A trigger of its own holds that for this kind alone, as 0062 does now for all.

### 1. The walk

| | Step | What holds there |
|---|---|---|
| 1 | "Go on with Northwind" is a link to `/outside/go/{login}`, as today | A row in `outside_begun`: the hash of the request's id where the hash of the `state` is, the browser and where they were going sealed. Then a 303 to their address with the request in it |
| 2 | They sign in there. Their page posts the answer to `/outside/saml/{login}/answer` | **Outside of `site::enter`.** That one refuses what another site posts, and gives a browser that shows no cookie a new one. Here every browser shows none, so the new cookie would take the place of the one that the sign-in waits for. No `Set-Cookie`, ever, is a test |
| 3 | The answer is read (`Returned::read`), the waiting row is found by `asked()`, and only then is anything kept: the posted text, sealed, with the time at which it came, under a random value. The waiting row stays | One for each request; a second one that holds takes its place, as when somebody loads their page again. It goes with the waiting row, after ten minutes |
| 4 | A 303 to `/outside/answer/{value}`. Now the cookie is there | The waiting row's browser has to be this one. The text is read once more, with the time from step 3 and the certificates of now |
| 5 | In one transaction the kept answer and the waiting row are taken out, and the assertion is written into `saml_seen`. **Then** the session begins, by 44's `person_of_account` and `shown` | |
| 6 | Unknown account, ended there, a no, a fault: 44's pages | |

**Other than ADR 0010 says:** the assertion is used up before the session begins, and not in the same transaction, because 2a begins the session in one of its own. If the program ends in between, somebody signs in once more. Never does one assertion count twice.

**A refused answer** leads by a 303 too, to `/outside/saml/{login}/no`, with the name of the fault, since only there is it known who asks: an admin who is trying reads the whole sentence and what to set, everybody else "An admin can mend it" with a number. The fault in the address can be typed by anybody, so it is one of our own names or nothing, and the log says so (`brought_by_browser`, as 2a built). What is lost: which app they were going to. The page says "Begin again in the app that you came from".

**Somebody who begins at their side** (the tile in "My Apps" and the like) brings an answer to no request. It is refused, and the page is no dead end:

> **One more step**
> You came from a page of Northwind's own. Hallkeep signs in only whoever begins here. Your sign-in there still counts, so this takes a moment.
> **[Go on with Northwind]**

The button is step 1. Nothing of the answer is used. So "starting from their side" is never built, and its risk never comes: an attacker who sends somebody an answer of the attacker's own brings them to a button that signs them in as themselves. Whoever makes the tile can give it our link in place of this.

**What is asked for:** the request names our id, our address and the POST binding. It is not signed. It asks for no kind of name: Okta and Google refuse a sign-in when the kind that is asked for is not the one that is set there. "Use another Northwind account" sets `ForceAuthn`. No `RelayState` is sent, and one that comes is not looked at.

### 2. What of 44 is used, and what differs

| | Used as it is | Differs |
|---|---|---|
| **Matching** | `outside_people`, by login, issuer and name; the page of an unknown account | The key is (organization, issuer, name) today, and here **the issuer is a text that an admin types.** A Keycloak has the same one for OpenID Connect and for SAML, so a name that somebody chose in the one could take the place of an id in the other, and shut its owner out. The key gets the way the server speaks as a fourth part, and an organization has one SAML login for each issuer |
| **Connecting** | "I sign in here already", **Connect**, by means of their own from just now; taking off; what a recovery does | nothing |
| **Somebody new, somebody ended** (part 3) | invitation, digits, `lets_in`; whoever was ended is known by issuer and name, also after the login was made again | "Everybody who comes by it" is allowed: it is their own server |
| **What it proves** | for this organization alone, as of the login's edition, never as "just now" | `signed_in_at` is there for part 5, where it stands for `auth_time` |
| **Its second step** | the organization says whether it trusts it | `AuthnContextClassRef` is not used: most servers say "password" whatever was done |
| **Trying** | only by an admin, tried since the last change, signs nobody in | It shows also which certificate signed, which others never did, and what kind of name came |
| **Turning off, what it let in** (2b-1) | all of it | nothing |
| **Turning on** (2b-3) | an owner, by means of their own, tried before | "New, not audited" beside the switch, and names that are addresses (section 4) |
| **The turns to ask a server** (2b-2) | not needed: we never ask theirs | A limit on reading in its place (section 3) |
| **Settings** | title, `lets_in`, 20 logins at most | No client ID, no secret, no narrowing. Issuer, the address of their sign-in page, certificates, the attributes for address and name |

**Our side has an id and an address of its own for each login:** `https://login.example.com/outside/saml/{login}`, where our metadata is, and `/answer` below it. With one id for all, an answer that Northwind's server made for one organization would count at another that uses the same server.

**The issuer is empty at first and is set once.** Many servers show theirs only when they have ours. From then on it never changes, as with every other login; another server is another login. Without that, whoever changes it takes over the people who are known by it.

**A name of at most 255 bytes.** The crate takes 256 letters, which can be 1,024 bytes; the column takes 255. Longer ones are refused with the crate's words.

### 3. What a stranger can do at the address for answers

Anybody can post there, without having begun anything. In this order, so that the cheap comes first:

1. The body has at most 320 KiB: `LONGEST_POSTED` and what a form makes of `+`, `/` and line breaks. The route has a limit of its own; the other pages keep their 16 KiB. While it comes it counts as a long one (R55).
2. The network's share (`Try::SignInBegun`). A sign-in takes three of these, not one: 1,000 at once and five a second for a network are then 333 sign-ins at once and 100 a minute from one office. If that is too few on a Monday, step 4 can count under the row it has.
3. **Is anybody waiting at this login?** One look in the index. If not, "This sign-in is over", and nothing is read. A stranger can make one wait, but only at a login that is on.
4. A turn: **two answers are read at once in each copy, one of them for a network,** on a thread of its own, and whoever waits longer than three seconds is told that many are signing in. An honest answer takes 0.06 to 0.24 ms, so two turns are thousands a second. The worst took 327 to 622 MiB for a hundred, some 6 each, so two are about 12 MiB. Both numbers are from a Mac, and are measured anew in 45e, in a container of 256 MB.
5. Only what holds reaches the database, and one for each request that waits: at most 256 KiB for each, and only their own server's signature gets it there.

A login's readers are kept in memory by its version, a hundred at most, since making one takes longer than reading an answer.

### 4. Whose certificate, and who may change it

Certificates stand in a table of their own, so that adding one is no change of the login. Up to ten, each with who added it, when, its last day and when it last signed an answer (written once an hour at most).

| | It is off, and nobody is connected | **It is on, or somebody is connected,** whichever is first |
|---|---|---|
| **Add a certificate; change the address of their sign-in page** | an owner or an admin | **an owner alone,** by means of their own from just now. An agent's request waits for one, also where agents need no yes |
| **Take one away** | an owner or an admin | an owner or an admin: it lets nobody in |
| **The issuer** | set once | never |
| **Which attributes hold address and name** | an owner or an admin | the same: nobody is known by them |

Why an owner: whoever has the key to a certificate comes in as anybody who is connected, owners too, and only an owner reaches those. An owner has means of their own there, so nobody can shut themselves out by it. The address is in the row because whoever changes it sends people to type their password somewhere else.

**One that was there before anybody was connected** would get past that: an admin adds a certificate of their own while nobody is, an owner turns the login on and connects, and the admin comes in as the owner. So "an owner alone" does not wait for the first who connects, it begins with the switch. And **whoever turns it on is shown every certificate and the address of the sign-in page, each with who set it and when,** and which of them changed since it was last on. The console shows it before the button, and the API gives it with what it answers. The owner's word is for that list and no other: the request to turn it on names what was shown, and is refused with the new list when anything of it changed in between. When it is turned off again and nobody is connected, an admin may change them as before, since the next switch shows all of it anew.

**What the readers of 45c found in this, each with its test in the part that builds it:**

1. **The list says which certificate is the server's** (45g). A name and a date do not show that one is false. So the owner tries the login on that same page, by themselves, and a certificate that did not sign that try is taken out, or kept only by a tick of its own beside it. Nothing is ticked beforehand, and an admin's try does not count for it. One that is an authority's (`CA:TRUE`) says so: a file can bring it beside the server's own, and whoever holds the authority's key would come in too.
2. **One key can be in two certificates** (45d the store, 45g the page), since a server can make its certificate anew with the key that it had. Taking one away because somebody else may have its key takes every one with that key, and adding one says that its key is there already. They are compared by the public key.
3. **Two at once** (45d). Whoever adds or changes a certificate or the address holds the login's row, as the switch does. Tried in both orders: the owner's switch is refused with the new list, or the adding is refused.
4. **Who set it** (45g, 45h) is a name and an address, "you" for whoever reads it, and earlier names as approvals show them. For an agent, on whose word it did it.
5. **An agent can ask to turn it on** (45g). Then the list stands on the page of the yes, and the yes counts for that list.

**Adding one** ends nobody's sign-in and leaves the login on. That it was tried is gone all the same, since the next one to turn it on has to try it. **Nobody can try the new one before their server uses it,** and the page says that.

**Taking one away asks why, with no answer chosen:**

| | What it does |
|---|---|
| **Their server uses another one now** | Nobody is signed out. From now on nothing that it signed counts, a kept answer neither |
| **Somebody else may have its key** | A new edition: everybody who came by this login signs in anew. Then 2b-1's page, with whom it let in |

The last one cannot be taken away while the login is on: turning it off is the way, and is quicker. If the ones that stay have never signed anything, the page says so before the button.

**After its last day a certificate goes on counting** (45b). 60 days before it, and until there is another or it is gone, Home says so to whoever may change it, as with our own.

### 5. The parts

Lines are guesses, tests included. Each can go to `main` alone.

| | What | Lines | Needs of 44 | Migration, refusals |
|---|---|---|---|---|
| **45c** | **The crate's other half.** The request, by the library, with the id from `Begun`; our metadata; reading theirs (id, address by redirect, the certificates that sign) with refusals in words; the target for it | 700 | nothing | none; R65 grows |
| **45d** | **Set up by the API, all of it off.** The kind `saml`, its settings and certificates, the metadata read before saving, our values, the walls, the log, `kinds`; the key of `outside_people`; the trigger that keeps it off | 1,300 | part 1 and 2a, on `main`. It writes in the files of PR 240, so after that | **0078, R68** |
| **45e** | **The walk,** for a try and for a sign-in (which nobody can turn on but with SQL, as in 2a): sections 1 and 3, `saml_seen`. **Two readers** | 1,500 | 2a, on `main` | with 0078; R68 |
| **45f** | **Real servers through the program,** the weekly job, and what the nights lack (sections 6 and 7) | 800 | nothing | none |
| **45g** | **A certificate that changes while the login is on** (section 4), with the warning. **Two readers** | 900 | **2b-3:** an owner's word, by the way that turns one on and gives one a new secret. From 2b-1: what it let in | **0079, R69** |
| **45h** | **The switch.** The trigger goes, "new, not audited", names that are addresses | 400 | **2b-3.** And before it: 45e to 45g on `main`, two readers, 50's attacker, the eight hours | **0080**; R68's last part |
| **45i** | The console's form, the command | 1,000 | **part 4** | none |

45c can begin now, 45d after PR 240, 45e and 45f after that, all of them before 2b-3. If 45e grows past 1,500, the sign-in moves to a part after the try. A real customer can use it after 45h by the API, and after 45i in the console. In a configuration file it comes with part 7 of 44, never "on". (Built there: its address, its certificates and the attributes that are read.)

**R68, as I would write it:** Somebody who comes in by a SAML answer that this browser did not ask for: with no cookie or another browser's, by the address with the random value alone or a second time, by an assertion that counted before, or by one that nobody asked for; an answer that waits when the login, its certificates or its edition are not what they were; rubbish that ends a sign-in, sets a cookie, is written down or keeps others from signing in; somebody taken for another because two servers, or two ways of one server, have the same id; a SAML login that is turned on before it may be.

**R69:** A certificate, or the address of the sign-in page, of a login that is on or that somebody is connected by, changed by anybody but an owner by means of their own from just now, or by an agent without a yes; a login turned on, or a yes to it said, by somebody who was not shown every certificate and the address, with who set each and when, or that is no longer as it was shown; one that is taken away and still counts, in a session too when somebody else may have its key, or by another certificate with that key; a login that is on and has none; nobody told before one ends.

**0078 has:** the kind and its columns, with checks that no kind has another's; `outside_certificates` (with who added each, and when) and `saml_seen` with their walls, who set the address of the sign-in page and when, when the login was last turned on, both policies for removal and their lines in `TABLES`; two kinds of row in `outside_begun`; the fourth part of the key of `outside_people`; the trigger.

**Tests that decide**

- Every answer of `tests/saml/hostile` posted to the running program: nobody is signed in, the sign-in that waits is as it was, and the honest answer after it is taken.
- The page after the 303: no cookie, another browser's, a second time, after the login was turned off, after the certificate was taken away, after the restart of the program.
- Two tabs at once, both signed in. Fifty posts of one answer at once: one session.
- The answer to an admin's try used for a sign-in, and the other way round.
- One server for two organizations, and one Keycloak by OpenID Connect and by SAML in one: nobody is taken for anybody.
- An admin with a certificate of their own, in both orders: added before the login is on and anybody is connected, where the owner who turns it on is shown it with the admin's name and the time; and after either, where it is refused. Changed between the showing and the switch: refused.
- A hundred of the worst answers from ten networks, while sixty people of an office sign in.

### 6. Real servers

| Server | What is asked of it |
|---|---|
| **Keycloak 26.8.4** | A whole sign-in as it comes, which signs only the outer part. Persistent names. Its key changed while people are signed in, old and new beside each other. `ForceAuthn`. An encrypted answer, refused with what to set. Signed in by OpenID Connect and by SAML by one realm |
| **SimpleSAMLphp 2.5.6** | As it comes: `transient`, refused with what to set, then with a persistent name. Both parts signed. A no of its own |
| **authentik 2026.11.1** | Its three ways of signing. **The tile on its page,** so an answer that nobody asked for |
| **A second Hallkeep** | It speaks SAML to apps, so it can be the other server, without a container: for the walk in the usual tests. It proves little of the reading, since both ends are `samael` |
| **Shibboleth** | It is not in the ticket. Universities have it, and it writes `InclusiveNamespaces`, of which no real answer is in `tests/saml/sent`. Its makers give out no image, by what I found; others do. Worth one try, and a row in `later.md` if it takes longer |

Each with a real browser, three of them for the step after the 303, and each answer kept in `tests/saml/sent` where it is of a new kind. Cases there are signed by keys that exist nowhere else.

**What Docker cannot tell:** Entra ID, Okta, Google and AD FS. Nobody has signed in to them with this. The guide says so beside each until somebody has.

### 7. What a night has to show

PR 233 shares 180 minutes between all targets. There are 12, so **`saml_answer` gets 15 minutes a night,** and the eight hours of "Done when" would take 32 nights. So 45f adds:

- **An eight-hour run of these targets alone,** started by hand: `fuzz.yml` gets the names of targets as an input. A machine ends after 150 minutes, so for each target it is four runs of two hours that go on from each other's inputs. **At most four machines at once, at night, and never beside the mutants.** What it finds is sealed as the nights' finds are (PR 233): no input, no log and no word of it in public before it is mended. It counts for the lock file and the state of `crates/saml` that it ran on. When either changes before the switch, it runs again.
- **How many answers were taken, beside how many were tried.** A run in which none was taken looked at refusals alone and shows nothing. A night with none is red.
- **`saml_signed`, a new target.** A fuzzer cannot sign, so altered answers seldom come past the signature. This one makes up what an assertion says and what stands around it, signs it with a key that is thrown away, and holds what comes out against what was signed. A reader's trial of that kind (45b, four million) found nothing and is not in the repository.
- **`saml_their_metadata`** (45c), since an admin pastes what somebody else sent.

It has shown enough when all three targets went through without a find, each took some, and the bytes of a few hundred that were taken are those that `xmlsec1` hashed. What it cannot show is that a person is who they say: that is for the readers and for 50.

**The weekly job** reads `samael`'s open issues and those closed since it last ran, and turns red for one that it has not seen. It cannot tell which are about reading, so somebody looks and enters the number. What an issue says stays out of the public log: only its number is printed.

### 8. The words

**The form** (console; the API's sentences are the same). It is added by its title first, since our values have the login's own ID in them. Then our side, since most servers show theirs only afterwards:

```
 Add your company's own server, by SAML

 For Entra ID, Okta, Google Workspace, Keycloak, AD FS and others. If
 yours can do OpenID Connect too, take that: it changes its keys by itself.

 What stands on the button       [ Northwind                            ]
 [ Add it, turned off ]

 Then, on the login's own page:

 Put these into your server
 Where it adds an app by hand. Many read the first and need nothing else:
   Our metadata          https://login.example.com/outside/saml/0193...   [Copy]
 v It asks for them one at a time
   Our ID                https://login.example.com/outside/saml/0193...   [Copy]
     Also called entity ID, identifier or audience.
   Where answers go      https://login.example.com/.../answer             [Copy]
     Also called ACS URL, reply URL or single sign-on URL.
 Have it tell Hallkeep people by an ID that never changes, not by their
 email address. An address can go to somebody else one day, and whoever
 has it then comes in as the person before them.

 Tell Hallkeep about your server
   Its metadata: the link, or the text of the file
                                 [                                      ]
                                 [ Read it ]
   No metadata? Type these three.
   What it calls itself          [                                      ]
     Also called issuer or entity ID. It cannot be changed later.
   Where people sign in          [                                      ]
     Also called SSO URL or login URL.
   Its certificate               [ -----BEGIN CERTIFICATE-----          ]
```

**After "Read it":** "Read from sso.northwind.example. Nothing is saved yet. It calls itself ... People sign in at ... Look at this address: is it your company's? It signs with one certificate, good until 9 February 2031." It says what is missing where something is: "It takes sign-ins only by POST, which Hallkeep does not send. Look for an address with HTTP-Redirect." The link is read once. Hallkeep never goes back by itself, because whoever changed that page could then come in as anybody.

**After a try:**

| What came | What it says |
|---|---|
| All is well | "It works. You came as **8f14e45f**, Robin Vega, robin@northwind.example. Nobody was signed in." And who that would be here, as 44 has it. Then of the certificate that signed: "Signed with **3F:A2:...**, added by Kim on 3 February." And of each other: "**81:0C:...**, added by Robin on 4 February, has never signed anything. If your server is not about to use it, take it out." |
| The name is an email address | "**Your server tells people apart by their email address.** If Robin leaves and somebody else gets robin@northwind.example, they come in here as Robin. Set the name ID to something that never changes, then try again." |
| A new name each time, encrypted, not signed as needed, another id, another address, the clocks | The crate's sentences (`Fault`), and below each: "Its settings call this ..." where the server is known |
| Nothing came back | Stands before the try: "If your server shows a page of its own that says no, it does not know Hallkeep yet. Compare our ID there, letter for letter." |

**Before it is turned on,** beside 44's "Whoever runs this server can come in as anybody here who uses it, as an owner too":

> **New, not audited.** Reading SAML is where login servers have been broken most often. This was tried against the known attacks, and by AI agents that its makers set on breaking it. Nobody from outside has audited it yet. If your server can do OpenID Connect, use that.
>
> [ ] Your server tells people apart by their email address. I make sure that an address never goes to somebody else, or I take them out here first.

The second stands only where a name in the last try was an address. By the API it is `names_are_addresses`, without which turning it on is refused with that sentence.

**Certificates, on its page:**

```
 Certificates that Hallkeep takes answers by
   3F:A2:...   last signed today at 10:12         until 9 February 2027
   81:0C:...   has not signed anything yet        until 9 February 2032
                                                          [ Add one ... ]
 Is your server about to use a new one? Add it here first and leave the
 old one. Nobody notices. Take the old one out when the new one has signed.
```

| Where | Words |
|---|---|
| Adding | "Whoever has the key to this certificate can come in as anybody here who uses this login, as an owner too. Take it from your server's own settings, not from a message." |
| An admin who may not | "People come in by this login, so only an owner adds a certificate. Send them this link." |
| Taking away | "Why? ( ) Our server uses another one now. Nobody is signed out. ( ) Somebody else may have its key. Everybody who came by this login signs in again, and you see whom it let in." |
| Home, 60 days before | "The certificate of Northwind's login ends on 9 February 2027. Your server will need a new one, and Hallkeep has to have it before that. Sign-ins go on after this day." |
| An unknown certificate signed | In the log, for the admins: "An answer was not signed by a certificate that is set up here. If your server has a new one, add it." It does not name the one that came: anybody can post one |

**The guide** has one page for each server, with its own names. Read today, not tried: at Google the name is the primary email unless it is changed; at Entra ID it is the user principal name, and the kind `persistent` gives an ID made for the one app; Okta calls our two values "Audience URI (SP Entity ID)" and "Single sign-on URL".

### 9. Left out

- **Signing out** there or from there. As in 44.
- **Encrypted answers** (ADR 0010).
- **Requests that we sign,** and sending them by POST. Some servers can demand it. When a customer's does.
- **Reading their metadata again by itself.** Later it could tell an admin that it names another certificate, and change nothing.
- **Roles and groups** from the attributes. As in 44.

### 10. The questions, and their answers

All eight are taken as they stand here (2026-12-29), the first with its sentence and its tick, and with a line in the hand-over.

1. **A name that is an email address: refused, or taken with a warning?** Taken, with the sentence and the tick of section 8. Google sends it as it comes, and to refuse it keeps honest companies out. What it costs: the tick can be untrue, and then somebody's successor comes in as them, unless they were ended here before.
2. **Who changes a certificate once the login is on or somebody is connected?** An owner alone, and once somebody is connected also while the login is off. The price: a company whose owner is away waits, and it happens every few years.
3. **Does a certificate that is taken away sign people out?** Only when somebody else may have its key. Otherwise everybody is signed out each time a server changes its key, and people learn to put that off.
4. **`SessionNotOnOrAfter`, the time at which their server wants the sign-in to end.** Passed over in the first version, and the guide says so. Our own rules say how long a sign-in lasts. A row in `later.md`.
5. **Is one SAML login for each issuer in an organization enough?** Yes. A second one to the same server has no use that I can see, and with two an admin could hold a name in the one that belongs to somebody in the other.
6. **Shibboleth beside the three?** One try in 45f. If none of the images runs with a setup of a page or so, it becomes a row in `later.md`.
7. **May 45d and 45e be on `main` long before the switch?** Yes, as 2a was: the trigger refuses whatever a route, a file or a yes would say, and only whoever runs the database can turn one on.
8. **Numbers:** 0078 to 45d and 45e together, 0079 to 45g, 0080 to 45h, R68 and R69.

**Looked up today** (2026-12-29, search results on the makers' own and others' guides, no page read whole and nothing tried): the three servers in "The guide", that a kind of name which is asked for has to be the one that is set (Okta, and by others' guides Google), and the images of Shibboleth.

**Not known:** what Entra ID does with a request that names no kind of name; how often companies' servers demand signed requests; whether the three seconds and the two turns are right on a small machine.
