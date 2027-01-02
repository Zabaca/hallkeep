# 32. Signing in to apps by SAML

**Outcome:** the apps that companies pay for and that take only SAML let people in through Hallkeep.

**Read:** ADRs 0004, 0009 (its list of duties is part of this ticket); `docs/research/saml-library.md`.

**Owns:** `crates/saml`, its modules in `store`, `api` and `console`; new rows in `docs/refusals.md`.

## 32a, ahead of 31

The crate alone, since it needs nothing of the others: reading a request, making and signing an answer, our metadata, reading the app's metadata, every duty of ADR 0009, with its fuzzing and `xmlsec1` in CI. No database, no pages, no route: what the rest has to give it is an argument. 31 then finds a crate that works, and this ticket goes on with storing, pages and whole sign-ins.

## In parts

Each goes to `main` alone and in this order, after 17. **Nothing can make a SAML app before 32e-2**, so what is on `main` until then can be reached by nobody. Lines are without tests and are guesses, by what the front check and OIDC took.

| Part | What | Owns | Migration | Lines |
|---|---|---|---|---|
| **32b Keys** | One key and certificate for each organization, made when its first SAML app is. The next one beside it, the change to it, the end of the old one. `Signer` opened from one organization's rows. Ends in 60 days: found for Home | `saml_keys.rs` in `core` and `store` | 0032 | 700 |
| **32c What is kept** | An app's connection: its id, addresses, certificates, name id, attributes, what is signed. A person's id from elsewhere for one app. The ids of requests, for ten minutes. What is kept of a request while the person signs in, `wants` with it. Each new kind of log entry with its `Event::risk` | `saml.rs` in `core` and `store` | 0033 | 1,300 |
| **32d Signing in** | Redirect and POST, from my apps, `decide_access`, the posting page, our metadata at its address. One whole sign-in with an app that python3-saml makes | a crate of its own, `crates/saml-sign-in`, so that `crates/saml` stays without a clock and a database; its lines in `server.rs`; the memory of names in `core` and `store` | 0044 | 2,300 |
| **32e-1 Beside the others** | An app with SAML stands in the list, has a page, is changed, turned off and removed, by the API, the command, files and the console. Answer addresses are compared by host and port | `App` in `core`, `apps.rs` in `store` and `api` | none | 1,000 |
| **32e-2 Setting up by the API** | An app with SAML is added, changed and looked at before by the API; the organization's keys and what its apps are told, by the API and the command. Who is still in is said wherever somebody acts on it | `saml.rs` and `saml_keys.rs` in `api`; `setup.rs` in `saml-sign-in`; `saml.rs` in `cli` | none | 1,400 |
| **32e-3 Metadata, people's ids and the command** | The app's metadata, pasted or fetched through `outgoing.rs`, shown before it is saved. The ids that people have at an app from before. Adding, changing and all of this by the command. `add_saml_app.rs` goes | the same files | none | 800 |
| **32e-4 Files** | Files, plans and exports, so that no way in lacks a setting that another has. "Do not hold this app to what it asks for" | the connection in `config`, `plans.rs` | 0034 | 1,200 |
| **32f Explaining and trying** (18) | Each refusal of `crates/saml` has its step, its reason and its fix; trying shows the name id and the attributes | `explain_saml.rs` in `core`, `store` and `api` | 0035 | 900 |
| **32g Console** | Adding an app, its page, changing the certificate, the line on Home. Cut under "32g on paper" | `console/src/apps/saml` | none | 1,200 |
| **32h Judges** | SimpleSAMLphp, mod_auth_mellon and GitLab, whole, once now and then weekly; GitHub's rules as its pages say them. Stage 6 runs the same against the image of a release | `tests/saml`, a weekly job | none | 500 |

32f, 32g and 32h can be built side by side.

**What waits for a person when an agent asks** (17; whoever does it by hand signs in again first)

| Change | Waits |
|---|---|
| An answer or start address on a host that the app did not have | as soon as somebody was given the app, like a redirect address |
| What people are called at the app: the kind of name id, or where its value comes from | as soon as somebody was given the app: everybody there becomes somebody else |
| A person's id from elsewhere | always: it says who they are at the app |
| What an attribute is filled from, when it carries groups or roles | as soon as somebody was given the app: they decide rights there |
| Going over to the next key | always, when any SAML app was given to somebody: each app that does not know it lets nobody in |
| The app's own id or certificate, only new addresses on a known host, what is signed, checking requests or not | with more than ten people or another organization, like a new secret |
| Making the next key ready, showing it | never |

**What each part has to hold**

- **32b:** the store gives the id, the key and the certificate as one thing, from one read in the organization's own scope, so that nobody can put two together. `OurMetadata` is made from the same. A test with two organizations holds both. The key opens only in its own row (R29).
- **32c:** two name ids of one app that are the same when folded (`casefold` over `normalize(.., NFKC)`, in a unique index) are refused when saved, since they may be one person there. This goes for ids from elsewhere, and for those against the permanent ones.
- **32c:** Slack is `https://slack.com` for every workspace, and Microsoft 365 too has one id for all. So two apps of an organization may have the same id, but no address in common. The app is found by the organization, its id and the address asked for. With several and no address, the request is refused.
- **32c:** going over to another key waits for a person always, since 32b knows of no app. 32c counts in `Did` whether any SAML app was given to somebody, and `Did::risk_of` lets `SamlKeyActivated` through when none was. What is not known waits.
- **32c:** attributes are filled from a list of sources and never with fixed text. Groups go out by short name. If titles or outside ids are ever sent, they are refused when unfit and not cleaned, because they decide rights at the app.
- **32d:** an address goes out as a name or an attribute only when it is the person's own and they have shown so, as with OIDC. An app that calls people by it lets nobody in without one, and the page says what to do.
- **32d:** our cookies do not come along when another site posts to us. A request by POST is read, kept and taken up again at an address of ours, or everybody would sign in anew each time.
- **32d:** the posting page escapes the address and `RelayState`, and `frame-ancestors 'none'` stays. Without the script there is a button.
- **32d, what the app asked for cannot be forgotten.** In the review of 32a somebody answered without reading `Request::wants` and got a normal signed answer. So `Answer` gets a field that has to be filled, with what was asked and what was proven, and `sign` refuses when the two do not fit. Whoever leaves it out does not compile.
- **32d, `exact`:** the answer names the very class that was asked for. For `PasswordProtectedTransport` that is this one, not `unspecified` and not something stronger: python3-saml asks for it unless it is told not to, and with `failOnAuthnContextMismatch` it takes no other name.
- **32d, what meets `PasswordProtectedTransport`** (decided by the lead, for the owner's list): a passkey, a password with or without its second step, and a code by email. A code by email alone opens an organization only where its own rules take it with one step, and whoever has a second step was asked for it before there was a session. So the class lets nobody in whom the rules keep out. The first is held by `decide_access`, the second by the sign-in pages (`first_shown` in `sign_in.rs`), not by the decision. Each of these has a test:
  - `decide_access` says yes first. The class is worked out from the proofs that opened this organization by its own rules, and not from any proof in the session. `Granted` has more: a code by email stays among its proofs beside a password also where the rules take no codes, so 32d leaves out what the rules do not take.
  - A code by email counts for this class alone. It never counts towards a second factor, also not beside a password, unless the organization's rules take it so.
- **32d, any other class with `exact`,** a second factor above all, is met only by what was proven. Otherwise the app gets `AnotherWay`.
- **32d:** limits (`Conditions`) and a set of attributes that the app asks for are left to us by the standard. The person is let in, and an admin is told that they are not kept.
- **32d:** the address and access are looked at again after the person signed in. An id is taken once.
- **32d, the memory of names. 32e lets nobody make an app before it stands.** What an app was told somebody is, it takes them for ever after. So each name that went out, or was given by hand, is remembered:
  - For one app, by the folded name, and also of people of other organizations whom the app is open to. It belongs to the organization and the app's own id, so it outlives our row and the connection.
  - It is asked when an id is set, and at each sign-in before the answer goes out. Whoever would come in under a name that was somebody else's is not let in until a person has said so, knowing whose it was.
  - **All who had it before are named,** not the last one alone.
  - **Somebody who left keeps theirs.** Their address in new hands is that question too, also when they never had an id of their own. What only says "take it from them first" is for people who are here.
  - **Of people of another organization the admin of the app is told neither name, address nor organization:** only that the name is in use at this app by somebody whom they cannot see, and so cannot be given. `was` does not help there, and an agent does not get it by waiting, also where agents need nobody's yes.
- **32d:** an agent that adds an app with the id of one that is in use, or gives an app such an id, is told so and waits: requests to the old one that do not say an address stop (`NoApp::Several`).
- **32d:** a test holds that whoever had an id counts among the people whom a change is about (`Event::changes_people`), and that an owner among them takes an owner.
- **32d:** a page of ours posts the answer to the app, and the browser holds that page's `form-action` against the app's address, and against wherever the app sends people on to. Tried on 2026-12-27 with Playwright's Chromium 161.0.8219.4, Firefox 162.0.1 and WebKit 27.2: with the app's address or origin named there, Chromium and WebKit stop as soon as the app leads on to another host, as many do after taking an answer; Firefox goes on. So this one page allows the scheme (`https:`, and `http:` for an app that was registered with it) and is held by other means: it has one form, to the one registered address of this answer, everything in it is escaped, and no other page of ours differs. A browser test begins with a password and not with a passkey, and its app sends people on to another host.
- **32d, from 32c:** a person whose address nobody may be told yet is asked for their word at `/address`, like on the way to any other app. `open_by_saml` says so where it says `NoAddress` now, and also when only an attribute needs the address.
- **32d, from 32c:** an app that knows people by their address opens only for whoever has shown it. So an entry that it was opened tells an admin that much, though it says `not_said` of the address (ADR 0002).
- **32d:** over about 3,000 groups there is no answer (`TooMuchToSay`): a sentence for the person, and one for the admin that says to send fewer.
- **32e:** the first key is made with the first SAML app, in the same transaction: `Tx::begin_saml`. The key itself is made before that, since it can take a second on a slow machine. `docs/signing-key.md` gets what to do about a key for SAML that does not open, and `docs/approval/README.md` that another key waits.
- **32e, from 32c:** before it is saved, `saml_sign_in::fits` has to have said yes, and `is_person_id` for a person's id: the store knows neither. The console's `area.words.ts` gets the names of the settings (`saml.*`).
- **32g, from 32c:** when the names come from another place, whoever has an id from elsewhere keeps it. The page says how many do.
- **32g, from 32c:** when an id was somebody else's, the store says whose (`saml_person_id_was_taken`). The page shows that sentence before the yes, and sends the change again with `was`.
- **32g, from 32d:** an id that somebody of another organization has cannot be given (`saml_person_id_elsewhere`), and nobody can give one up for another organization yet. The page of an app that is open to others says so, and what their admins can do gets a way of its own.
- **32d-2, from `written-addresses` (PR 120):** an app that names people by address gets nobody whose address is not said to be theirs (`NoAddress`). On the way in everybody whose address is not said is asked, with mail or without, and whether or not it is shown elsewhere, also where the address is only an attribute. "Not now" counts for the session and the app. At an app that names people by address it cannot lead on, so the page says what then.
- **32e, 32g, from 32d:** changing an app's id says what stands in its way (`saml_id_fixed`), and changing an address says when "another account" is over with it.
- **32e, 32g, from 32d:** adding an app, and its page, offer "This is another account there, with people of its own" (`another_account`) where the id is there already. The app's page shows of which others that was said. `docs/approval/README.md` says that an app under an id from before waits always.
- **32e, 32g, from the review of 32d-1:** a person who moves an address themselves is not stopped, and reads before they save what it does, in numbers: "The word ends for 2 apps. 14 people have a name that somebody else has there, and each waits until somebody says whose it is." It is a sentence and no question. It did not come with 32d-2, since no plan and no route can answer for an app with SAML yet: 32e brings the two numbers in the answer of the plan and of the API, and 32g shows them.
- **32f, from 32d-2:** what is wrong with a request by SAML is in the log with a reference, and why, but what to do about it is not explained yet: those sentences speak of OpenID Connect. The page that shows an app's troubles needs its own for SAML.
- **32e, from 32d-2:** `crates/hallkeep/examples/add_saml_app.rs`, by which the tests in a browser add an app, goes when the command can.
- **32g, from 32d:** `saml_name_refused` counts in the console where `app_refused` does: under a number that somebody quotes, among what lately stopped people at an app, and where it is explained why somebody cannot open it.
- **32e, from the review of 32b:** the next key is opened before it is let sign, since one that was sealed with a lost ring could be let and then signs nothing. It is opened before the question is asked, not only when the yes comes: until then the approval and the log take the certificate's fingerprint from the row, which nobody has checked against the key, so whoever can write in the database could have the log name another (seen by hk-r11-1; nobody gets in by it). `docs/signing-key.md` names SAML where a ring is lost.
- **32e, from 32c:** `docs/approval/README.md` says what waits of an app with SAML, and that an id which belonged to somebody waits always. The setting for agents in the console says so too.
- **32e:** when an agent asks for another SAML key, the log says "asked for an approval (stops sign in)", the raw word, since that sentence expects an app. It names the organization's SAML sign-in instead.
- **32e:** a key for one app cannot make an organization's first SAML key, so it cannot turn its own app to SAML. That stays so, and the refusal says what to do: a person, or an agent for all apps, makes the key once.
- **32g, from the review of 32e-3:** an id that is given to somebody and that Hallkeep never heard of rests on the admin's word alone. So the page says to look at the app whose it is there, before the yes.
- **32g, from 35's part 3:** any app with SAML is not in the picker. `?open=new-app.any-saml` says today "Hallkeep knows no app of this name that it can add.", with a way back: the console reads the list of templates, which leaves the general ones out, and `GET .../templates/any-saml` answers with its settings and blanks. Its two blanks and what goes into the app are what `apps/saml/AddBySaml.tsx` shows for the nine; it needs a name asked first, and its own title does not read in "Add ..." and "Put these into ...".
- **32g, from the review of 32b:** after a theft the old key is to be ended at once, since the metadata names its certificate until then: the page says so where the change is made.
- **32f:** going over is offered only with the sentence that each app has to have the new certificate first, and names the apps that somebody was given.
- **32e-2, from the review of 32e-1:** who is still in is said wherever somebody acts on it when a person leaves. `hallkeep app remove` answers "Nobody can sign in to it any more" and `hallkeep access remove` says nothing of it; the agents' `person_leaves` says that "every sign-in of theirs to an app" ends; `explain.rs` in `api` says of an app that was turned off "which ends every sign-in to it". None of that is so with SAML.
- **32e, 32g:** an app whose requests are to be checked has to send them by redirect. Slack's page says that it posts, so its check stays off, and the setting says why.

**First and last name:** Slack, Notion, Figma, Linear, Zoom and Atlassian take a first and a last name. We keep one name, and nobody can split it rightly. Both are asked for as fields of their own in [35c](35c-first-and-last-name.md). Until then these attributes are not offered.

## Build

- **Signing in** started by the app (redirect and POST) and started from my apps, through `decide_access` like every other way. The answer goes only to a registered address, never to the one in the request unless it is that one.
- **Our metadata** and certificate for each organization, at an address and as a file. Changing the certificate: the next is shown first, both can be told to the app, and nobody is warned after the fact: Home says so 60 days before one ends.
- **What the app gets:** name id (address, a permanent id, or one kept from elsewhere), attributes by the names the app wants, groups. The usual settings suit GitHub, Slack and Google as their pages say; the rest is under Advanced.
- **Everything ADR 0009 lists:** 64 KiB, length of the ID, odd characters, `NotBefore`, Slack's qualifiers, no empty signature, a signed request without a certificate, errors of our own.
- **The app's metadata** is read for four things only (its id, its addresses, its certificate, whether it signs), pasted or fetched by the client of 31, shown before it is saved. DOCTYPE refused, size limited.
- Not in this version: single logout, encrypted answers.
- **Refused, each with a test:** an unregistered address, another organization's app, an old or repeated request, a request altered after signing, a name that breaks out of its element, somebody without access.
- Explaining and trying a sign-in (18) work for SAML too.

## Done when

The checks ADR 0009 asks for run in CI, and each is seen to fail on an altered answer. Whole sign-ins with SimpleSAMLphp, mod_auth_mellon and a self-hosted GitLab pass in the weekly run and once now. Property tests over names in many scripts read back what went in.

## Result of 32a

Built 2026-12-27: `crates/saml`, with nothing that calls it yet. `samael` was looked at again first and `=0.1.0` stands ([research](../research/saml-library.md), part 6).

**What the rest of 32 has to know**

| | |
|---|---|
| Reading | `Asked::read` says which app claims to have sent a request; `Asked::answer_at` says where it asks to be answered, to find the app when several have one id, and to tell an admin which address is not registered. `Asked::of` holds it against that `App`, the address it came to and the time. While the person signs in, keep the id, the address, `RelayState`, `again`, `quietly`, `proven` and **`wants`**: without it, a second factor that was asked for is forgotten. Take the address through `App::address` afterwards, so that the app counts as it is by then |
| **Asked for beyond an answer** | `Request::wants`: a way of signing in (`RequestedAuthnContext`), a kind of name, limits, a set of attributes. The crate does none of it and no answer speaks of it, so an app that does not look takes it as done, a second factor above all. 32d does what is asked, or signs a `NoAnswer` with `AnotherWay` or `AnotherName`. Nobody is refused for limits or a set of attributes. `AllowCreate="false"` is not told; that is harmless while no name is made for a request |
| **Sent again** | The crate has no memory. Each id is to be taken once for an app, and kept for twice `REQUEST_COUNTS_FOR` (ten minutes) |
| Answering | `Answer::sign` and `NoAnswer::sign` take a `Registered`, so the address and the app always belong together. A `Signer` holds the login's id, its key and its certificate, so the sender and the key belong together too: open one only from rows of one organization, read in its own scope. The ids are 160 random bits each. A `Posted` goes into no log |
| Keys | `NewKey::make` gives the private key as PKCS #8 bytes for the key ring, and the certificate to store as it is |

**Decided here**

- **A signed request without a certificate** is read as if it had no signature, and `Request::proven` is false. There is no "check it if there is one": whoever alters a request can take the signature away too.
- **An app that signs has to send its requests by redirect.** One by POST has its signature inside the document, and ADR 0009 does not check those. Such an app works with its check turned off, and the page has to say so.
- **What a person is called is told as it is or not at all.** ADR 0009 takes odd characters out of values. In a name that decides who somebody is, that could make one person's name into another's, so such a name refuses the answer (`UnfitName`). Attributes are cleaned, and a line break of any kind in one becomes a space.
- **Every document is read again before it goes out**, and has to say what was meant, with each signature filled.
- **A request that names a person** (`Subject`) is refused, since the app would take whoever signs in for that one.
- **An app has at most 100 addresses and ten certificates.** Every request, by anybody, is tried against each certificate.
- **Metadata in a list** (`EntitiesDescriptor`) is read when one app is in it, also beside login servers. Of several apps none is chosen: the refusal says to give the file of the one app or to type its id and address.
- **What an app sent is shown short and in plain letters:** `AnswerAt` prints as at most 300 letters, odd ones as numbers, and nothing of what stands behind `?` or `#`, which can be a secret.
- **An RSA key of 2,048 bits, and a certificate for five years.** Longer is common, but about 2030 is how long such a key is thought good for.
- An address may begin with `http://`. Whether it may be saved is for `config`, as with OIDC.

**Measured** on an arm64 Mac, release build: an answer signed twice and read again 3.2 ms, a request read 0.01 ms. The fuzzers `saml_bytes`, `saml_request` and `saml_metadata` ran six minutes each, over 15 million inputs, and a reviewer's over 127 million: no crash. `scripts/test-saml` takes about a minute, most of it making the three images.

**Not checked**

- A real app, SimpleSAMLphp, mod_auth_mellon and GitLab: they need the pages.
- `Scoping` in a request (which login servers may be asked): `samael` passes over it and gives no word of it. It means nothing while Hallkeep signs people in by itself, and has to be looked at again with 44 and 45.
- The private key is wiped where we hold it. The library leaves parts of it in memory (research, part 6).

## Result of 32b

Built 2026-12-27. Nothing calls it on `main` until 32e, so nobody can have such a key yet.

**What there is**

| | |
|---|---|
| One thing, from one read | `SamlLogins::saml_signing` gives the id, both sealed keys and their certificates of one organization, by one statement in its own scope. `SamlKeys` has no part that can be exchanged |
| The id | `<origin>/saml/<id of the organization>`. It is stored nowhere: the installation's origin and the organization's id never change, and no short name is in it, which does. The key is sealed for the same organization, so with another one's id it does not open |
| Keys | One signs and one can be beside it: the next, or the one before. `begin_saml`, `add_next_saml_key`, `sign_with_saml_key`, `end_saml_key`. The two change places in one statement, and the database takes no third |
| Opening | `hallkeep-saml-sign-in`: `new_key`, `open` (a `Signer`), `certificates` and `metadata`, all from the same `SamlKeys` |
| **A certificate to show or to tell** | Only through `certificates`, on the console and in the API too. It opens the key of each and leaves out a certificate that is not its key's own, since whoever can write to the database could put theirs there and sign in as anybody at the app that took it. What is left out comes back beside it, with what to do: log it, and show it to whoever looks at the keys. With none left it is an error and never metadata without a certificate |
| For Home | `SamlKeys::ends_soon`: from 60 days before the end of the certificate that signs, until another one does |

**Decided here**

- **There is a way back.** After going over, the key before stays beside the new one and in our metadata until somebody ends it. If an app was forgotten, an admin goes back and nobody is locked out while they look for it. So the old one has to be ended before another next one is made, and the refusal says so.
- **A certificate is called `Hallkeep <the id of its key>`.** Two by one name are taken for one by OpenSSL and `xmlsec1`, so an app that was given both would refuse what the second signs, and that is the moment of going over. `scripts/test-saml` tries both programs with two that are trusted, in both orders. The name says nothing of the server or the organization. The key identifiers that a certificate can carry as well are not in it: `samael` writes none.
- **Whoever says yes to a key that signs already is told so,** and that nothing was done. For a key that is gone, that it is gone. Asked for by hand, going over to the key that signs does nothing and is no error.
- **A key is named when it is to sign or to end,** so a page or an approval that is old does nothing to another key.
- **A yes is for one certificate.** The entry and the approval have its fingerprint (SHA-256), its end, whether it is the way back, and since when its key stood beside the one that signs. All of that is part of what a yes is held against. So when the next key was exchanged meanwhile, or signed and was left again, the same request is shown anew and nothing is done.
- **Going back waits for a person as well.** Ending the one beside does not: nothing is signed with it.
- **Going over and ending go past a full line** (`take_away`): they are the answer to a key that somebody stole.
- **A certificate that has ended does not sign again.** One that ends while it signs goes on: many apps never look, and to stop would lock out everybody at those too.
- **An ended key leaves nothing behind** but its entries in the log. What it signed is good for minutes, and nobody asks us about it later.
- **`crates/saml-sign-in` begins here and not in 32d,** with the keys alone: the store may not know `keys` or `saml`, and something has to bring the three together.

**Tried:** real keys through the whole of it, also with the rows of two organizations exchanged in the database (`hallkeep` `saml_keys`); 20 at once for the first key and for the next; one going over while another ends that key; every mutant of the new files (54, of which 28 do not build and one was left, which has its test now).

**Left**

- The words for the API's four new codes name no address yet, since the routes come with 32e.
- A sealed key names its ring key like everything that is sealed. A ring key that was taken out of the ring closes it, and the way on is another key: tested.

## Result of 32c

Built 2026-12-27. Nothing makes such an app on `main` until 32e.

**What there is**

| | |
|---|---|
| An app's connection | `SamlApps` in `core` and the store: found by the organization and its id (together with whatever strangers ask at that moment), added with the organization's first key in one transaction, changed as a whole. `saml-sign-in`: `fits` before it is saved, `app` for `saml`, `from_which` for a request |
| A person's id from elsewhere | One for each app. It goes before whatever everybody is called by there |
| Opening an app | `open_by_saml` does all of it in one transaction and says who the person is at the app. Whatever can turn out to be over comes first, so a refusal uses nothing up, but for one: a request that was answered before ends what waited here with it |
| A request that waits | `KeptRequest`, with all that the app asked for. A field that this version does not know makes it unreadable, so nothing that a newer one kept is passed over |

**Decided here**

- **More about attributes waits than the table above says.** An agent could fill `groups` from a display name, and the app would take somebody's name for their rights. What an app gives rights by only the app knows. So any attribute that is new or filled from something else waits, once somebody was given the app. One that is taken away waits when it had groups or roles.
- **This is a reason of its own to wait,** `changes_who_is_who`, so that whoever is asked reads that people can become somebody else, and not that addresses change.
- **An id from elsewhere stays with whoever had it when they leave,** or the next one to get it would be them at the app. Somebody can take it from them by hand.
- **Whose it was is remembered.** While somebody has an id, nobody else gets it. Once it was taken from them, whoever has it next opens there what was theirs. So it is given only by whoever says whose it was (`was`), and before that they read it: "At Payroll this id belonged to Kim Park, who left on 3 March 2026. Whoever has it opens what was theirs." A person reads it in the answer, and whoever is asked by an agent in the question. It is the same words, but that they are theirs again, for whoever gets back their own. The log has both names. What was an owner's takes an owner.
- **An agent always waits for that,** also where the organization lets agents do everything else at once (`agents_need_approval`).
- **Nobody comes to such an id by their address.** Whoever would be called so because they have that address now is let in only after somebody has given it to them.
- **Not looked at:** by which address an app knew somebody before they had another one. Only the last one who had an id is known, and nobody any more when the app's connection was removed. All three are 32d's, in its memory of names.
- **An owner's id takes an owner,** like everything that makes somebody else an owner somewhere.
- **The clash is looked for twice.** When an id is saved: against the other ids of the app, and every member's address and permanent id. And when somebody opens the app: against the ids, because they can have got their address since, or come from another organization. Whoever has the id is let in, and the other one is not.
- **The id of a request is kept for 70 minutes, not for ten.** A person has an hour to sign in, and one request can be sent twice before that. That is an hour and the ten minutes in which the request itself counts. The sweep that clears the other rows of an hour clears these too. Nobody fills the table without having signed in: a row is written only by `open_by_saml`, with the answer that it is for, after a yes of `decide_access` and for an address that the app has.
- **Several apps with one id and a request with a number:** refused like one without an address, since each app counts for itself.
- **An id or an address of an app has up to 1024 bytes,** where the standard says letters, because one index holds both.

**Tried:** the whole way with a real certificate, through the store and back (`hallkeep` `saml_apps`); 20 answers to one request at once over two copies.

## Result of 32d-1

Built 2026-12-27: the memory of names, and nothing yet of the way in, which is 32d-2. Nothing makes an app with SAML on `main` until 32e.

**What there is**

| | |
|---|---|
| `saml_names` | Who was called what at an app while it had this id, one after the other. Rows are only added. The app, the id and the name are one hash. It has no key and is no secret: whoever reads the table can try addresses |
| `saml_app_ids` | What each app ever called itself, every address where it took answers under that id, and what it was told last. What any app was told under an id counts for each that has it, whether the first was removed or is still there |
| At a sign-in | The last who had the name comes in, and nothing is written. A name that nobody had is theirs from then on. Anybody else is not let in (`SamlOpened::AnothersName`), and the log has `saml_name_refused` under the number that they are shown |
| When an id is set | Everybody who had it at the same place is named, and `was` has to name them all. Whoever left with that address counts, also if they never opened the app here. An id that somebody of another organization has is refused, whatever `was` says and whoever asks (`saml_person_id_elsewhere`) |
| An app that can be taken for another | One with an id that was there before, or at a server (host and port) where another app gets or got its answers, whatever its id and the path. An agent waits for a person with each that it adds or changes: always, also where agents need nobody's yes, with however few people, and whether the first app is there, moved, has another id or was removed. The question says what the earlier one was called and told, all its addresses and how many people it knew, and the same of this one (`saml_id_shared`). An agent waits as well before an app that knew somebody gets another id |
| `saml_other_accounts` | A person can say of an app that it is another account at the same service, with people of its own (`another_account`, when it is added or later). An agent that asks for it waits, always. Then each of the two can have somebody of one name, once whoever gives it has read who has it at the other and said that they keep it (`at_other_accounts`). It is said of the apps that are there and of the addresses and the id that they have: it is over, for both, once either gets an address that it did not have, or the id again, and a third app meets the names of both |
| An app's own id | It is fixed (`saml_id_fixed`) while the app has ids given by hand, or was said to be another account. The program says so, and a trigger holds it. Names from sign-ins do not fix it, so a slip can be put right after a first try |

**Decided here**

- **Turns in place of a beginning and an end.** The name is whose turn was the last. So a row never changes and nobody can remove one. Of two at once the second waits for the first. When an id is taken away it stays theirs until somebody else is given it.
- **What an app is told last is written last.** The name counts from the same transaction that lets the person in, so nothing counts as told that was not. If signing fails after that, the name is kept though the app never heard it.
- **Also whoever is here now with the same address** keeps somebody of another organization from coming under it. The app can know them by it from before Hallkeep.
- **What somebody is called anyway is not asked about** when an admin gives them that as an id, once they had it last.
- **The same id in an organization is the same app,** whichever row or address (hk-r11-1, in the review of 32c). The real app knows its own id and the organization's key, and nothing of our rows. An agent could remove an app and make it again, or move it aside and put another one there, and gave out a name or an attribute without a question. Two workspaces of one service ask a question too many until a person has said that they are two.
- **A name belongs to the app's own id, and to its address.** With another id at another address the names are looked up anew, and those of before stay with the old one.
- **A name that is given at one app is given at each with its id,** so whoever had it at another one does not come under it there any more, also with an id that an admin gave them. The turn says over which others it was given. When two accounts become one again and each has somebody of a name, neither comes in under it until an admin has said whose it is. Saying again what is so already settles it.
- **What an app was told** counts for the others also when it was said to be another account, before and after that.
- **A person who moves an address themselves** is asked nothing more. The word is over, the log says so, and each name that two people have then waits for a word of its own.
- **An app with another id at the address of another one** waits when an agent does it. A service that looks at whom an answer is for would refuse it, but not every one does.
- **An attribute that would have waited at the first app** does not get by at a second: that one waits as a whole, and the question has the attributes of both.
- **A name that somebody else has at the same place takes a role that reaches them.** Two apps are one place when they have one id or one address, however that is written, and one that was removed counts as what it was. It is so when a name is given, and when two apps come to be one place, by themselves or in a plan, for the names that two people have by then. Whoever has left counts with the role that they left with, and somebody who belongs to another organization alone as an owner. Otherwise it is refused (`role_above_own`), and an agent with that role asks for an owner's yes. Whoever comes by themselves under such a name is not let in, and hears of nobody.
- **At one address a name is one person's,** the last to whom it was given, whatever was said of the two apps. At two addresses with one id both can have it, never by silence: whoever gives it says whether the other one keeps it (`at_other_accounts`, and `--at-other-accounts` in `hallkeep saml give-id`). Whoever had the name only at the other app is told of with that app.
- **Who waits where two apps come to one place is known before.** The look at a change, a plan and the answer count everybody who has a name that somebody else has there, name the first three and the other app, and say who can settle it. It goes by the id and by the address, also where it is said again that the two are two accounts, and in a plan by where all of its apps get to (`would_meet`).
- **What a plan does stands on the heap.** In the release build a yes that makes an app takes 189 of the 2,048 KiB of a thread's stack, the same as before, and in a debug build the step under test went from 2,052 to 1,436. Measured on a Mac, not on Linux.
- **"Another account" is not taken back.** Whoever said it wrongly removes the app and adds it again.
- **A sign-in holds the app's connection** from reading its id until the name is written. Whoever changes the app waits that long.
- **How many people an app knew** is in the question and not in what the yes is for, or each sign-in in between would undo the yes.
- **The log of another organization** hears that its person was not let in, and not whose the name was. The app's own organization hears nothing of that.
- **An organization that is removed:** no version removes one. One that does takes along the names of its own apps. Its people keep theirs at the apps of others.

**Tried:** 30 pairs under one new name, and 30 times an admin giving a name to somebody while another comes under it, each over two copies; that a name is found by the index among 20,000; five ways of putting another app in the place of the first, each with agents that need a yes and that need none; 20 pairs of apps that get one id at once, and 30 pairs of people who come under one name at two apps with one id; a change of the id while somebody is on their way in.

**By chance** (`saml::by_chance`): an agent and a person add, change, remove, give, take, say "another account" and answer late, while people of two organizations come, addresses change hands and somebody leaves. A model of the real apps, which knows only its own id, the workspace of an address, a name and a person, says whether somebody came as somebody else without a word that named them, and whether the question showed what was there. 3,000 steps in each run; 24,000 were clean by hand. It finds the first head of this ticket (c7745864) wrong within seconds, by the names alone too, and five of six faults that were put in: the sixth, that what was told before the word is forgotten, takes it more steps and has a test of its own.

**Not checked:** the mutants of the new files, since the machine was busy.

**Left:** somebody of another organization who is not let in has nobody who can give the word: the admins of the app cannot see them, and their own do not have the app. The way for that comes with the one for giving a name up (32g).

## Result of 32d-2

Built 2026-12-27: the way in. Nothing makes an app with SAML on `main` until 32e.

**What there is**

| | |
|---|---|
| `GET /saml/{organization}` | What the organization's login says of itself to apps (metadata) |
| `GET`, `POST /saml/{organization}/sign-in` | Where apps send people. By POST nobody is looked at, since our cookies do not come along: the request is kept, and the browser comes back to `/saml/continue` |
| `GET /saml/{organization}/open/{app}` | From the page of somebody's apps, for an app that has no address of its own to open |
| `GET /saml/continue` | Back from signing in, from choosing an organization and from "Is it yours?". The request is held against the app as it is by then, access is decided anew, and the address is read in the transaction that opens the app |
| The page that brings the answer | One form to the one address, sent by a small script, or by its button. A policy of its own (ADR 0008) |
| `crates/visits` | What OpenID Connect and SAML do alike with somebody whom an app sent: the kept request and its cookie, the session, tries, the choice between organizations. It was in `oidc`, and is there no more |

**Decided here**

- **Nothing goes to an app before its request holds.** Until then there is a page of ours with a number, which repeats nothing of what was sent, and an entry in the organization's log that says in our words what was wrong. Of what was sent only an address that is not registered is there, in its short form.
- **An organization without SAML has no such addresses:** 404, and nothing is written down.
- **What the app asked for beyond an answer** (`Request::wants`): a class of signing in is met only by what this organization's rules took. A passkey, or a password with a second step, meets the two names that are in use for several factors (REFEDS and Microsoft's). Whoever could still do it is sent to sign in, once; otherwise the app gets `NoAuthnContext`. `minimum` and `maximum` count only for a class that is named and was proven, `better` never.
- **An outside login alone meets no class.** Nothing is known here of how somebody signed in there. python3-saml asks for `PasswordProtectedTransport` unless told not to, so an app that keeps that setting lets nobody in who came by an outside login alone.
- **Everybody whose address is not said is asked first,** where the app calls people by it and also where it is only told it. An app that asks for no page (`IsPassive`) has nobody asked. Somebody who signed in by an outside login alone is not asked either, since whoever runs that could sign in as them. "Not now" leads on to an app that is only told the address. One that goes by it lets nobody in then, and the page says how to change that.
- **Limits and a set of attributes** that an app asks for are not kept, and the entry of the opening says so (`not_kept`).
- **What would be too long for an app** is found before the opening is written down, by making the answer once on trial when the letters of its groups and roles, in each attribute that has them, could be too many. The person is told, and the log has `saml_answer_too_long`.
- **If signing fails after the opening is written down,** the entry and the sign-in to the app stay, though the app heard nothing. Everything that can be tried before is: the key is opened first.
- **Going back** does not send an answer a second time.
- **Whoever opens an app over and over keeps no admin from what they do with it** (from the review of 32d-1). Postgres lets any number share a row past whoever waits to have it alone. So there is a queue for each app before its connection is held, as there is one for each person, and whoever comes after an admin waits behind them. In it are a change of the connection, another name and removal. Closing the app to an organization, or its giving the app up, waits in a queue of those alone who come from there: with many grants it takes seconds, and one organization is not to keep another's people out. That queue is before the app's, so that whoever waits in it holds up nobody in the other. Turning it off and taking access away wait for nobody who comes in. With ten connections of one person without a pause, a change and another name each failed before.
- **An app that needs a first and a last name** (`needs_full_name`) lets in whoever lacks one, as with OpenID Connect (35c). What there is comes from the organization that they came through, and never from another.

**Tried:** the whole way against the running program (`hallkeep` `saml`); with an app that python3-saml makes, which signs its requests (`scripts/test-saml`); in Chromium, Firefox and WebKit with a password, to an app that leads on to another host, by redirect and by POST, with the script and without. In this walk only Chromium stopped when the app's address was named in the policy, and not WebKit as in the try above. 100 requests at once by a stranger take 5 transactions at most.

**Not checked:** an app at work, such as Slack; that comes with 32e and 32h. The mutants of the new files.

**Left:** the app is told `Origin: null` with the answer, in all three browsers, since our pages say where somebody comes from to nobody else (`Referrer-Policy: same-origin`). An app that takes forms only from origins that it knows would refuse it, and cannot allow `null`. `strict-origin` on this one page would name our own address, which the app has anyway. It stays as it is until an app is met that needs it (32h).

## Result of 32e-1

Built 2026-12-28. Nothing makes an app with SAML on `main` until 32e-2.

- **`App` has either connection** (`AppConnection`). What every app has works for one with SAML by the API, the command, files and the console: list, page, name, title, address to open, first and last name, on and off, removal, access and roles.
- **In the API `oidc` and `settings` can be null now,** and there is `saml`, which can only be read yet. A program made from the description has to look for null.
- **What belongs to OpenID Connect is refused with `app_not_oidc`** and changes nothing: each setting under `oidc`, a new secret, a front check, and in a file each such line by its name.
- **`sign_ins` is null for it.** An app with OpenID Connect comes back for its tokens, and one with SAML says nothing, so nobody knows whether somebody got in.
- **An export has what every app has,** and a line which says that a file does not say how the app uses SAML.
- **Answer addresses are compared by host and port alone** (`saml_server`), and are saved, shown and sent as they were given: the app compares what we send with its own address as a text, so another form of it would let nobody in. Paths are not compared at all, since servers do not agree on which of them lead to the same page (`/saml;%2F..`, `/x%5Cx%2F../saml`). HTTP on 80 and HTTPS on 443 are one server. So an agent that adds a second app at one host waits for a person, whatever its path and its id, and an app moves within its host without that only as long as no other app is or was there. The question says so: "Another app, Notes, gets or got its answers at the same server."
- **Turning it off or removing it says what that does to an app with SAML:** nobody can sign in any more, and whoever is in it stays in until the app ends that itself, since it is told nothing. Removing it also says what goes for good: its addresses, its certificates and the ids that were given by hand. Added again, it knows the others by the same address or permanent id as before. The console, a plan, the note `app_is_off`, the API's description and the command's help say it.
- **Two points from the review of 32d-2:** a test of two apps that stay where they are and are said to be two accounts, and room in the console's test for two clocks.

**Tried:** against the running program (`hallkeep` `saml::an_app_with_saml_stands_wherever_apps_do`), and its page in Chromium, wide and narrow, light and dark (`console-apps-saml.spec.ts`).

**Left:** `hallkeep explain` and the page that explains a sign-in still speak of OpenID Connect for such an app (32f). One service behind two hosts, or behind a name and an IP address, is not seen as one: an agent that may act alone is not asked there.

## 32e-4 on paper

Written 2026-12-28, before anything was built. The table above has a line for it; what people meet is here. It was agreed to with two things more: whoever turns `answers_anyway` on is told what the app then no longer gets, and `saml read` says which kind of name the app asks for.

**In a file.** An app has a table with the names that the API has:

```toml
[apps.wiki.saml]
id = "https://wiki.example.com/metadata"
addresses = [{ address = "https://wiki.example.com/acs", number = 0 }]
certificates = []                  # Each in PEM, whole. They are public.
checks_requests = false
naming = { format = "email", from = "address", within = "", meant_for = "" }
attributes = [{ name = "displayName", from = "name" }]
signed = "both"
answers_anyway = false
```

- With it a new app is made, and `id` and `addresses` have to be there. In an app that is there, what the file does not say stays. Beside a field of OpenID Connect or a template it is refused, and an app never goes from the one way to the other.
- An export writes all of it. Applied again it changes nothing; elsewhere it makes the app, whose own settings page then needs the values of that Hallkeep.
- A plan says and refuses what `saml/check` does, from the same code, and waits for a person where the API waits.
- **`another_account = true`** counts only in a plan that makes the app or changes its id or addresses. It is a word about a moment: if it held for good, a third app with the same id would be set apart without anybody saying so. An export leaves it out and has a comment where it was said, and one at the other app.
- Not in a file: the organization's keys, and the ids that people have at an app.

**`answers_anyway`, "do not hold this app to what it asks for".** Some apps ask for a way of signing in, or for a kind of name, that nobody here can meet, and cannot be told not to. Today such an app is told no and nobody gets in. With this on:

- Whoever the organization's own rules let in gets in, with the name that the app is set up to get. What was asked and is met is still named as it is today. What is not met is never said to be: the answer has `unspecified` for the way, and the true kind of the name. R48 stays as it is and gets a test for this.
- An app that looks at the answer turns the person away itself. This helps only the ones that ask and do not look.
- A new sign-in that the app asks for (`ForceAuthn`), or that no page is shown (`IsPassive`), is kept as before.
- Each opening has in the log what was not kept (`not_kept`: `way`, `name`), beside the two that are there.
- It is off. Turning it on can take away a second factor that the app asked for, so an agent that asks for it waits as soon as somebody was given the app. The API, the command and a file can set it; the console with 32g.

**Two parts:** `answers_anyway` with 0034 first, about 300 lines, since a file has to know it; then files, plans and exports, about 1,000. The second needs `saml_would`, which came with the first round of 32e-2.

## Result of 32e-4, part one

Built 2026-12-28, on 32e-3. Migration 0034.

- **`answers_anyway`,** off until somebody says so: by the API, `hallkeep saml add` and `change --answers-anyway`. The console shows it and changes it with 32g. Nobody is sent to prove more for an app that has it, since the organization's own rules have been met by then.
- **What the answer says** is so: `unspecified` for a way that was not met, the way itself where it was, and always the true kind of name. The log has `way` and `name` beside what else was not kept.
- **Whoever turns it on is told** in the check before, in the answer, with the app as long as it is on, on the page where somebody allows it, and in the log: if the app asks for a second step, for another way to sign in or for another kind of name, people get in without that, unless the organization's own rules ask for it. Which of these the app asks for is not known before somebody comes, so all three are named.
- **An agent waits** for that once somebody was given the app, as `changes_sign_in_rules`, the reason that there was. Turning it off waits as whatever can keep more than ten people out does.
- **The kind of name that an app asks for** is read from its metadata (`name_formats`), with what to add it with (`naming`). `saml read` puts `--name-from permanent_id` into its command for an app that asks for persistent names. For one that asks for a new name at each sign-in, for another kind that is not made here, or that says none, it says before the command that nobody may get in, and what helps.
- **Where it failed,** the log and the explained sign-in name the kind that was asked for, the one that the app is set up to get, and what to set. What the app wrote itself is not in it.

**Tried with mod_auth_mellon,** each with the command as `read` printed it, and with `answers_anyway`:

| `NameIDFormat` there | as printed | with `answers_anyway` |
|---|---|---|
| emailAddress | in | in |
| unspecified | in | in |
| persistent, also with emailAddress after it | in, by the permanent id | in |
| transient, also with persistent after it | said before that nobody gets in, and so it is | in |
| none (it asks for transient then) | said before that nobody may get in, and so it is | in |

**Left:** files, plans and exports (part two, below). An explained sign-in says what to set also after somebody has set it (32f).

## Result of 32e-4, part two

Built 2026-12-28, on part one. No migration.

- **`[apps.NAME.saml]`** in a file has all that the API has, by the same names. With it a new app is made, off if the file says so; in one that is there, only what differs is changed, in the one entry of the plan that the app has. What does not go with it (OpenID Connect, a template, a front check) is told by its name, six of the settings of OpenID Connect at the line of the app's table as before, and a private key is refused before anything is sent.
- **An export** writes all of it, so the same organization comes out of its file again, also where the app was removed. A word of two accounts and ids that people have there are in comments.
- **A plan says what `saml/check` says,** app by app and with what to write into the file: whose id it shares, a word of two accounts that ends, who is called something else. How many people that is, is counted when the plan is made and again when it is applied, since it changes with everybody who signs in; a plan is not outdated by it.
- **What does not fit is told with its line,** everything at once: an id or address that is missing, no certificate for requests that are to be checked, an id that is fixed, an address that another app has before the plan or after it, and each value that the API would refuse.
- **An agent waits** with a plan where it waits with the change alone, since both go through the same place in the store. A plan that is only tried leaves nothing, not even a key.
- **The first key** is made with the plan that adds the first such app, before the organization is held. The answer then says where the values for the app's own settings are (`saml_app_to_be_told`).
- **`hallkeep saml read`** says beside `--name-from permanent_id` that an app with people from another login server may take each for somebody new, and how to give them their ids from before; and that the metadata is read again once the app asks for another kind of name.
- **Whoever is asked for a yes to removing an app that people came to by SAML,** and the agent that asks, read that whoever is in it stays in until the app ends that itself.

**Decided here**

- **`another_account` is a change of its own in the plan** (`saml.another_account`), so whoever reads it sees that it is said. Once applied, the file cannot say it later, and the note then names the change by itself.
- **An address that moves between two apps with one id takes two plans.** Each step is done by itself, so the plan names the app that still has it.

**Found on the way:** a yes to an agent's plan that made the organization's first key for SAML did nothing, since that key has another id each time and so the change was never the one that was shown. The key now counts among what is made (`Event::made`), and `approvals::an_app_with_saml_from_a_file_is_made_by_a_persons_yes` holds it.

**From the first round:** the word of two accounts was kept only against apps that were there already, so it was lost when the app that says it came first by its name, or when the other one got the id in the same plan. A plan now says it once all of its apps have their ids, and only then writes down who shares an id with whom. No note says "the same app" of two of which either says otherwise, nor that a word ends that the plan says again. The question on the approval page says "have the id of an app before it, as another account" where that is so.

**Tried:** the model of `config` with files by chance that have apps with SAML (`any_file`), against Postgres (`saml::in_a_plan`), and through the API from export to export (`api::parts::plans`).

**Not checked:** a real app from a file (32h). The mutants. Of the store's suite only what is about SAML, approvals and plans ran here.

**Left:** that a plan is told one note for each app, however many it adds with one id.

## 32f on paper

Written 2026-12-28, before anything was built.

**What somebody meets today,** by reading the code:

- Each fault in what an app sent by SAML has one answer: "How to mend this for an app that uses SAML is not explained yet."
- Two pages show a reference that `hallkeep explain` then does not find: the app knows somebody else by the same name, and the app would be told too much. The store looks for four kinds of entries, and theirs are not among them (`KINDS` in `store/src/explain.rs`).
- Asked by person and app, it says that somebody would get in, also where the app knows somebody else by their name, or knows people by an address and has none of theirs.
- "Robin got into Wiki" is said once an answer was sent. By SAML nobody here knows whether the app took it.
- An app with SAML cannot be tried.

### Part one, explaining

**The log says which refusal it was.** Today 14 refusals and more become three faults and a sentence, and an explanation cannot go by a sentence. So the entry `app_request_refused` gets a field `saml` with a code that never changes. It is in the details of the entry, so it needs no migration. An entry from before has none and is explained as today. The step and the code of the fault stay what they are, for programs that go by them. `Wrong::refused` names each refusal, and its "anything else" goes: a new one then does not compile before it has its words.

| `saml` | What is said to do | Who |
|---|---|---|
| `not_signed` | Have the app sign its requests, or stop checking them (`hallkeep saml change APP --checks-requests false`) | the app's keeper, or an admin |
| `wrong_signature` | Look first whether the certificate in the app's own settings is another one than Hallkeep has. Only then give it that one (`hallkeep saml change APP --certificate FILE`) | an admin |
| `unfit_signature` | Have the app sign with RSA and SHA-256, the one way that is taken | the app's keeper |
| `signed_inside` | Only a request by redirect is checked: send it so, or stop checking | the app's keeper, or an admin |
| `too_old`, `not_yet` | Open the app again. If it goes on, a clock is wrong: the time here is said beside it | the app's keeper |
| `for_another_address` | The app has another sign-in address than ours, which is shown | the app's keeper |
| `several_apps` | Several apps have this id: have this one name its address in the request | the app's keeper |
| `another_binding` | Have the app ask for its answer by POST | the app's keeper |
| `asks_for_someone` | Have the app leave the person out of its request (`Subject`) | the app's keeper |
| `no_issuer`, `unfit_id`, `another_version`, `too_long`, `unreadable` | What the app or its library sends wrong, one sentence each | the app's keeper |
| `email_names`, `persistent_names`, `other_names`, `name_meant_for`, `way_not_met`, `way_not_there` | What was asked for and not got then, and what to do as the app is set up now | the app's keeper |

- **To stop checking** is offered with what it means: from then on anybody can begin a sign-in in the app's name. The answer still goes only to the app's own addresses.
- **An address that the app does not have** is told beside the nearest one, as for OpenID Connect and by the same functions (`compare`). A command is there only for the same host, port and scheme, and only when the log has the address whole. It names all addresses, since they take the place of those that are there. Beside it stands that anybody can have sent this.
- **Two new causes,** at the step "answered":
  - `name_of_someone_else`: whose name it was, as far as the entry says it. Two ways out, with their commands: it is the same person (`hallkeep saml give-id` with `--was`), or it is not, and they need another id there. Whose it was in another organization is not said, only that nobody here can give it.
  - `told_too_much`: send fewer groups or roles.
- **Asked by person and app,** the store also looks up what they would be called there, by the function that a sign-in uses, and writes nothing. Somebody else's name is said as above. For an address that is missing it says only the condition: "Wiki knows people by their address. Whoever has not shown one, or does not want it told, does not get in." Which of the two it is stays with the person (ADR 0002).
- **"Got into"** becomes "was last sent to Wiki with an answer", with "whether Wiki let them in is not known here". Refusal R17 holds for such an app as well: once somebody was sent to it with an answer as it is set now, no command makes it less strict or gives it another address (decided by the lead after the first review).
- **Going over to another key** names the apps that somebody was given: in the command's answer, the API's and the question to the person who says yes. Ten by name and the rest as a number.
- **`is_too_much`** measures with letters that take the most room in XML (`docs/later.md`, from PR 148). Otherwise `told_too_much` is a page 500 without an entry in just the case that it is for.

### Part two, trying

`hallkeep try APP` prints `/saml/ORGANIZATION/try/APP` for such an app, and with `--sent ADDRESS` the very request that the app sent by redirect.

- **For whom:** `decide_trying`, as for OpenID Connect. Everybody else gets one answer, whether there is such an app or not.
- **What the page has:** the first thing that is wrong with the request. Otherwise the address that the answer goes to, what they would be called and of which kind, each attribute with its values, how they signed in as the app would read it, which parts are signed and by which certificate, and what stands in their own way or in that of others.
- **What it does not know** stands there too: whether the app has our certificate, and whether it takes the answer.
- **Nothing comes of it.** No answer is made for the page, not even one that is hidden: a signed answer is a way in for whoever has it. No name is remembered, no id of a request is used up, no sign-in to the app and no entry is made.
- **Of a request that was pasted** the age is not held against it, since it is always old by then, and the page says so. One from the future is.
- A request by POST cannot be pasted. The page and `--help` say it.

**Tests that come first,** each seen to fail:

- For each code: the app sends that request, `hallkeep explain` is asked with the reference from the page, and what it says is done. Then the same person gets in.
- Every command that is printed goes through a shell, as in ticket 18.
- An admin of an organization that the app is open to reads neither whose name it was nor what the app sent.
- A row beside R2's and R49's: after trying, the tables of sign-ins, names, requests and the log are as before, and no page has an answer in it. A stranger, a member and an admin of another organization get the same page as for an app that does not exist.
- The new address keeps the limits of `strangers.rs`.

**Not here:** the console (32g), which needs from this the codes and the link for trying. Certificates that have ended, or our own id given as the app's (`docs/later.md`): `saml/check` could say it, and that is a change of its own.

**Size:** two pull requests, about 550 and 450 lines without tests.

**Decided with the lead,** 2026-12-28: 0035 stays empty. Somebody without an address leaves no entry. To stop checking requests is offered as the last way, for `not_signed` and `signed_inside` alone, and never for `wrong_signature`: there somebody may really be sending requests in the app's name, and that is said. What an entry quotes of a request stands as text, and in a command only where it is plain.

## Result of 32f, part one

Built 2026-12-28, on 32e-4. Migration 0068, an index; 0035 stays empty.

- **Each of the 23 refusals of a request has a code** in the log (`saml` in `app_request_refused`), and `hallkeep explain` says for each what is wrong, who mends it and how, with a command where one does it. An entry from before says that the app is to be opened again, for a new one.
- **To stop checking requests** is the last way, for `not_signed` and `signed_inside`, with what it means. For `wrong_signature` it says that somebody else may be sending requests in the app's name, how to see that the certificate is the app's, and the command that gives it.
- **An address that the app does not have** is told beside the nearest one. The command with it is there only for the same place, and names every address that the app has.
- **Anybody can write a link that asks for something in an app's name.** So as soon as somebody was sent to an app with an answer as it is set now, an explanation by person or by reference has no command that makes it less strict, calls people something else there or adds an address. It says that people are sent there as it is set, that a link can cause this, and what the two sides are set to, for whoever sees it each time that somebody begins in the app itself: an app can have been opened from Hallkeep's own page alone so far. `set_at` of the app is moved by each change of how it is connected, so what was before that does not count. Opening the app to another organization is no such change, and a sign-in that is over counts as well (0068 finds those of an app: 0 rows in place of 1,043,901 on the large database). When it was somebody of the organization's own is said with the time, and of another organization without.
- **What an explanation says of a setting is of now.** The log has what was asked for and what the app was set up to get then, and nothing of what to do. An old reference says that it is mended once the kind of name, the address or its number, or the setting fits. For whom names are meant (`name_meant_for`) is not written down, so there it says to open the app again if that was changed.
- **Three new causes:** `name_of_someone_else`, with both ways out as commands; `address_needed`, which says the condition alone; `told_too_much`. All three are also found when somebody asks by person and app, without anything being written. For the last an answer about nobody, dated 1970, is signed, measured and thrown away (`SamlSetup::is_too_much`), and only for somebody whose groups and roles could be too much for an app that is told of them.
- **"Was last sent to Wiki with an answer"** stands where it said that somebody got in, since the app says nothing back.
- **Going over to another key** names the first ten apps that need the certificate, and how many more there are: in the answer and in the question to whoever says yes.
- **`is_too_much`** measures the longest id with the letter that takes the most room, so such an answer is refused before the app counts as opened, and has its entry.
- **An admin of an organization that the app is only open to** reads that the app sent something that does not hold. Neither what it was, nor what the app was told, nor whose name it was in another organization.

**Decided here**

- **Whether the way is open now is left open** (`now` is null) where it cannot be known: what another organization's app would call somebody, and whether an answer is too long where the key does not open.
- **An agent that gives somebody a name that was somebody else's waits for a person,** as before. The explanation prints the command all the same.

**Tried:** for each code the app sends that request to the running program, the explanation is asked for by the reference on the page, what it says is done, and the same person gets in (`saml::saml_explained`). What there is to change here is typed, what was refused is sent once more and gets in, and the same reference is read again. Twenty-seven lines that decide what is said to whom were broken one at a time, and each was caught.

**Not checked:** a real app (32h). The console, which shows none of it yet (32g). The mutants.

**Left:** asked by person and app about an app of another organization, it does not say what they would be called there. Explaining somebody who is in thousands of groups can take longer than a request may (`too_much_to_read`), as before.

## Result of 32f, part two

Built 2026-12-28, on part one. No migration.

- **`hallkeep try APP`** prints `/saml/ORGANIZATION/try/APP` for an app with SAML, and with `--sent ADDRESS` the very request that the app sent by redirect. One that comes as a form (HTTP-POST) cannot be tried, and the page and `--help` say so.
- **The page** has the first thing that is wrong with the request, with its code from the log and what would be right. If nothing is, it has the address that the answer goes to, what they would be called and of which kind, each attribute with its values, how they signed in as the app reads it, which parts are signed, and the fingerprint of the certificate that the app needs. Whether the app has that certificate and takes the answer is not known here, and it says so.
- **Who gets in** stands apart for them and for others: no access, the app is off, the name is somebody else's, no address, too many groups, or not the way to sign in that the app asks for.
- **It goes the way of a sign-in,** by the same functions, and ends before anything is written. An old request is judged as at the time that it names. The page says which time that is, and that nobody gets in if it is not when they tried it, since the app's clock is wrong then. One from the future is not taken.
- **What mends a fault** is not on the page: it sends to `hallkeep explain` with the reference that the app itself gets, since how an app is set up is judged there.
- **Whoever may not try** gets one page, whether there is such an app or not. Its words now say to look at the link, for both kinds of app.
- **Whoever has to sign in first** comes back to the same request. It is kept for their browser alone, up to 8 KB; with a longer one they sign in and open the link once more.

**Decided here**

- **An answer is signed to measure how long it is,** as at each sign-in where the groups and roles could be too much. It has a made-up name and the date 1970, but the person's real groups and roles, and the organization's real key. An app that does not look at the clock would take it, so it never leaves the function that measures it. It is signed where all answers are, apart from the web threads, and the database is asked everything before that.
- **It is said of the organization that they come through,** which the page names, for OpenID Connect too. A request by SAML names none, so it is the one where they have access: their name, their address and the rules are those of that one. Of several it is the app's own, or else the first that lets them in, and the page says that they are asked each time. An app that wants no page shown is told no then (`NoPassive`, `interaction_required`), and that is what it says. Who has access nowhere reads what the app's own organization would tell. Who may try is as before: only who looks after the app in its own organization.
- **What `hallkeep explain` finds is offered only where they come through the app's own organization.** It is asked of that one, and would tell the others to give access here.
- **IsPassive with ForceAuthn** is said to be wrong, without a code: the log has nothing against it, and nobody ever gets in.

**For whoever joins an app's own key (32g-4) with this:** a trial has to show and to sign with the key of the app that is tried. It has one place, `Visiting::trial` in `crates/saml-sign-in/src/trial.rs`, where `open_with_certificate` gets the app's id as `open` does. An explanation measures in `is_too_much` of `crates/saml-sign-in/src/setup.rs`.

**Tried:** each refusal of part one that can come by redirect, sent to the running program and then tried: the same code, and all tables as before (`saml::saml_explained::tried`). What a trial shows is held against the answer that the app then gets. Twelve lines were broken one at a time, and each was caught, and so were thirteen more after the first round.

**Not checked:** a real app (32h's list). The page in a browser with the console's look, but for its layout. The mutants.

**Left:** the console's own link for trying knows only OpenID Connect (32g). It came with 32g-5.

## Result of 32e-2

Built 2026-12-28. It came out as three parts: with metadata, people's ids and the whole command it would have been about 2,100 lines, and files come on top of that.

- **Adding:** `POST /apps` takes `saml` in place of `oidc`. The id and the addresses are asked for, and the rest has its usual value: people by their address, both parts signed, requests not checked. The first key is made with it.
- **What the app has to be given** is in `saml_settings` of each such app: our id, the sign-in address, the metadata's address, the certificates in PEM with fingerprint and end. The command shows it with `hallkeep app show`.
- **Changing:** `PATCH /apps/{app}` with `saml` and nothing beside it, since the two are saved apart and half of it could be done. What is not named stays. Certificates and addresses are given whole; one that the app has is named by its fingerprint. What was held together is saved only over the version that was read, also where the caller names none.
- **Before a change,** `POST /apps/{app}/saml/check` takes the same and changes nothing: how the app would be connected, and what else that does: a word of two accounts that ends, who waits then because two people have one name there, the id of others, and people whom the app knows who are called something else from then on. An id that is fixed and an address that is taken are refused there too. The change says and refuses the same, from one place in the store and one in the API. What somebody is called in another organization is not known here, so that is not counted, and it says so when one of the two apps is open to one, or people came from one to both. Whoever adds an app under the id of others, or gives one such an id, is told which and what goes for people then. An app is added from a template or with `saml`, and not with both.
- **The keys:** `GET /saml`, `POST /saml/keys`, `POST /saml/keys/{saml_key}/sign`, `DELETE /saml/keys/{saml_key}`, and `hallkeep saml show`, `new-key`, `sign-with`, `end-key`. The id and the addresses are told before there is a key, for an app that wants them first. A key that does not open is refused with `saml_key_closed` before anybody is asked for their word, and its certificate is shown to nobody.
- **`saml-sign-in` does what the API may not know** (`SamlSetup` in `core`): it makes keys, reads certificates and says which setting does not fit.
- **Who is still in** is said by `hallkeep app remove`, `hallkeep access remove`, the API's description (also where an app is closed to an organization or given up, and where somebody leaves), the agents' `end_access` and `person_leaves`. That an app was turned off is told of OpenID Connect alone where a sign-in is explained.
- **An explained sign-in** says of an app with SAML what is known, and that the way to mend it is not explained yet (32f). Before that it spoke of a client_id and a secret, and of tokens that such an app never comes for.
- **A template of a product that takes SAML alone** says that the command and the API can add such an app, and that no template sets it up yet.
- **In the log** an agent that asks for another key "asked to sign with another key for SAML, whose certificate each app has to have".
- `docs/signing-key.md` says what to do when such a key does not open and when the ring is lost, `docs/approval/README.md` what waits.

**Decided here**

- **No route of its own for the connection.** The app is read whole and has one version, so a second address for a part of it would be a second truth.
- **A person who adds an app under an id that is there already is not stopped,** and reads it in the answer. An agent waits, as before.

**Tried:** against the running program with the command (`command::the_key_for_saml_is_changed_with_the_command`) and by the API (`api::saml_set_up`).

**Not checked:** an app at work (32h). The mutants of the new files.

**Left:** for 32e-3 and 32e-4 what the table says. Until then an export has a line that a file does not say how the app uses SAML, metadata is read by a person, and an id from before cannot be given (both came with 32e-3). Of which others "another account" was said is shown by 32g.

## Result of 32e-3

Built 2026-12-28, on 32e-2.

- **Metadata:** `POST /saml/metadata` takes the text or the address where the app has it, and saves nothing. It says the app's id, its addresses, its certificates, whether it signs, and which apps here have the same id. An address is asked for over https and in public networks, unless `HALLKEEP_OUTGOING_NETWORKS` names others; Hallkeep follows it nowhere and reads 128 KiB. Pasted, it can have 256 KiB.
- **Ids from before:** `GET` and `POST /apps/{app}/saml/people`, `DELETE .../{person}`. One that was somebody else's is given only with everybody who had it named in `was`. An agent waits for that, as before.
- **By the command:** `hallkeep saml read`, `add`, `change` (with `--look` it changes nothing and says what would be), `people`, `give-id`, `take-id`. What every app has stays with `hallkeep app change`.
- **`read` prints the command that adds the app.** Whoever wrote the metadata wrote what is in it, so each part is one word, and the command is for a Unix shell or PowerShell, not for cmd, which is said beside it. A value that is not plain ASCII, or has a quote, a backslash or an exclamation mark, is in no command, and it says what to type by hand. The same check (`shown::in_quotes`) is behind the commands of `hallkeep explain` and of the comparison with an authentik; the console's "Copy as" has one like it (`oneWord`) and offers only the file where a value does not pass. That the certificates are left out is said beside it.
- **A file with a private key is not sent,** whatever it is given for, and nor is one on standard input.
- `add_saml_app.rs` is gone. The tests in a browser add their app with the command.

**Decided here**

- **Metadata is not saved, and adding does not take it.** Whoever adds an app gives the id and the addresses that they looked at. A yes to a change is a yes to those, and nothing is fetched again when it is saved.
- **The numbers of addresses stand before them** (`3=https://...`), since an address can end in anything.

**Tried:** against the running program with the command, from metadata to people's ids (`command::an_app_with_saml_is_read_added_and_changed_with_the_command`), and in a browser an app that was added that way.

**Not checked:** the metadata of a real service at its address (32h). The printed commands in PowerShell itself; a Unix shell reads them in a test. The mutants of the new files.

**Left:** for 32e-4 what the table says. A person's id at an app is in no file; it is said for one person at a time.

## Result of 32h

Built 2026-12-28. Nothing in the program was changed: none of the three programs found a wrong answer of ours.

- **`scripts/test-saml-apps`** starts a Hallkeep from the image and one whole program of others beside it, both over https by an authority of that run. Each is added by the very command that `hallkeep saml read` prints for the metadata at the app's address, and gets ours from our address. Then real browsers go through it: from the app, from my apps, somebody who was not chosen, a new certificate with both in between, one that the app was not told of (it has to let nobody in, or its signature check would be worth nothing), and the app turned off and on.
- **SimpleSAMLphp 2.5.6 and mod_auth_mellon 0.19.1** run at the end of `scripts/test-saml`: about a minute for both, and all of it 4 min 26 s on a busy Mac with the image there already. mellon signs its requests, which are checked, and has two apps under one id, each with people of its own.
- **GitLab CE 19.7.0** runs once a week (`.github/workflows/gitlab.yml`, and by the sweep when the timer did not come), in some ten minutes. The name id is the permanent id; address and name arrive; `external_groups` reads our groups in the free edition; somebody with an account from before gets it, but only where GitLab is told to join by address.
- **GitHub Enterprise** by its two pages: `saml::github_is_told_what_its_pages_ask_for`, with our template's own connection.
- All images and the release of SimpleSAMLphp are fixed by digest. mod_auth_mellon and Apache come from Debian's packages of the day.

**Found, all theirs**

- **mod_auth_mellon asks for a new name at each sign-in (`transient`) as long as its metadata says nothing of names,** which is how `mellon_create_metadata` makes it. Nobody gets in then, and Apache says "Unauthorized" and no more. `saml read` warns of just that beforehand, and `hallkeep explain` names it with the remedy: a `NameIDFormat` in the app's metadata. It reads our metadata only at a start or a reload.
- **SimpleSAMLphp's page says that it asks for `transient` unless told otherwise. It does not:** nothing in its request speaks of names, and it works as it comes. It takes our metadata from a file, which somebody has to fetch anew for a new certificate.
- **GitLab's page has room for one certificate alone** (`idp_cert_fingerprint`), so everybody is out while the key is changed. `idp_cert_multi`, which the page does not name, takes both. This and the three `omniauth_` settings that new and older accounts need are in `templates/apps/gitlab.json` now.

- **GitLab's joining by address (`omniauth_auto_link_saml_user`) gives an account to whoever has its address next.** Tried with somebody new at the address of somebody who had left here: they came into that account, although it was joined to the other's permanent id, and GitLab wrote theirs over it. Without the setting they are told that there is an account already, and whoever was joined before still gets in. So it is for the move alone, which the guide says now, and accounts of people who left are blocked in GitLab: then it lets nobody in, joining or not. Hallkeep cannot see any of this.

**`Origin: null` with the answer** (left by 32d): none of the three minds. The page stays as it is.

**Not checked:** GitHub itself. Groups at GitLab that need its paid edition. The same id at two apps with SimpleSAMLphp and GitLab. How long the judge takes on GitHub's machines, and whether GitLab fits there.

**Left:** whoever is invited to an address that somebody had before reads "No app here will know you from before". An app that goes by the address does, as GitLab above.

Somebody whom mellon turns away reads no reference to give to an admin, since the status that the app is told carries no message. `StatusMessage` could have it.

## Result of signing aside

Built 2026-12-28, after 32h. No migration.

- **Answers by SAML are signed apart from the web threads,** a few at once, as passwords are looked at (`saml-sign-in`, `signing.rs`). Also the one that is signed only to measure whether an app would take it.
- **Whoever is signed in goes before everybody else,** however long the others have waited. Among them turns go round, and one person or organization has only so many places at once ("Result of many at once", below).
- **A place is taken before the sign-in is saved.** Whoever finds none reads "Many people are signing in at this moment" (`many_sign_in`), nothing was saved, and the same request works again. There are only so many places that all of them get their turn on a slow machine too. Should one still take too long, the page is the same and the app is to be opened again, as it says.
- **An app's quiet question about nobody counts,** apart from the sign-ins that begin and with the same numbers. About somebody who is signed in it is not counted.
- **An app that asked quietly is told `NoPassive`** where there is no turn or its question is over the limit, up to an end, and after that it is the same page.
- **"Hallkeep cannot reach its database" is said only where nobody in this program heard from the database** while somebody waited. Otherwise it is "Hallkeep is doing as much as it can", also in the log.

**Left where it is,** since it was measured to take little, or only an admin or an app with a good secret can ask for it: ID tokens, logout tokens, the token of a front check, our metadata, opening the key, and the answer that an explanation measures.

**Tried:** each line that decides whose turn it is, where it is signed, and that nothing is asked of the database after a signature was broken by hand, and a test was red each time.

**Left:** in a crowd it is now a connection to the database that people wait for, for as long as a page waits for one. Whoever gets none reads that Hallkeep is doing as much as it can. Nothing was saved, and the same request works again.

## Result of many at once

Built 2027-01-02. No migration. Nothing that an app was told before changes.

- **Turns go round,** by the organization whose app it is and in it by who asks: a person, or a network for whoever is not signed in (a whole site of IPv6 is one). Whoever asks stands in one organization at a time, so nobody has more turns for having more organizations. The organization is the app's own and not the person's: anybody can make one of the latter by signing up, and then a crowd of them would have a turn each.
- **In rounds:** nobody has more than two turns before everybody else who waits had one. So whoever asked once gets their turn in time, as when it was first come first served: their sign-in is saved by then, and the same request cannot be sent again. Without rounds 38 of an office of 60 were out of time beside 20 people who never stopped, each for an organization of their own.
- **Places:** 500 for whoever is signed in and 400 for others, and 50 more of each for organizations that have few when one has the rest. That is 1,000 in all, as before, when it was 500 and 500. One person has 50 at most, and less as there is less room, so that twenty who never stop asking leave some for the next in the same organization.
- **Quiet questions have a count of their own** (`asked_quietly`), with the numbers of a sign-in that begins. One that comes as a form is kept until the browser is back, as a sign-in is, and that still counts as one: what a network may have waiting is reckoned from that count (`core`, `waiting.rs`), and with two counts somebody's own sign-in would go after two minutes in place of six.
- **Where there was no room for a quiet question** the app is told `NoPassive`, signed, at its registered address, read anew. It is the same whether somebody is signed in or not and whether they may open the app, so the app learns less than from an answer and nothing else. There are 50 at once and ten more in a second, for all together, they wait behind everybody else for two seconds at most, and after that it is the page (429, 503).
- **What could be too much is found by letters:** each byte of a group or role at the most that it can take, in every attribute that has them. So 200 groups under 50 names are measured, and 300 short ones under one name no longer are. Somebody with 200 or fewer was never measured before, so they are turned away only where it cannot fit whatever they are called: where it depends on that and their name is long, it is the fault after the opening, as before.

**Measured** on a busy Mac (load 14 to 35), debug build, one signature at a time, three runs of each in turn. How long somebody waits who opens one app after the other while others ask quietly without a pause, each 50 at once, half of the times:

| Who floods | Before | After |
|---|---|---|
| Nobody | 26 to 32 ms | 27 to 39 ms |
| 9 people of one organization | 1,012 to 1,022 ms | 260 to 290 ms |
| 20 people of one organization | 1,518 to 1,606 ms | 520 to 720 ms |

It is the same for somebody of the organization that floods and of another. As many were signed for in all.

**Measured of the line alone,** with signatures of 15 ms and one at a time, as on a slow machine (load 24 to 35, once each):

| Who never stops asking | Who comes | First come first served | In rounds |
|---|---|---|---|
| 20 people, each for an organization of their own, 10 at once | An office of 60, once each | All, in 4.7 s | All, in 1.4 s |
| 8 people the same, 30 at once | 100 | All, in 6.9 s | All, in 1.9 s |
| 20 people, 10 at once | 300 | All, in 9.4 s | All, in 7.7 s |
| 9 people of one organization, 50 at once | One person of another, five times | 8.2 to 9.0 s each | 0.05 to 0.36 s each |

**Left:** people wait for a connection to the database as before, in a line that does not go round by organization. Somebody who asks for much at once can now wait longer than before for the last of it, and be out of time with it, as others go in between. An app that asks quietly by a form takes two from what a network has to begin with for each person, one less than before.

## Result of 32g-1

Built 2026-12-28. Any app with SAML is added in the console, without a template and without the command.

- **The picker** has "Any app with SAML" under "Any app with OpenID Connect". Whoever types a name that is not known is offered both.
- **What goes into the app stands first** (`OurSide`): the metadata address, and in a fold the entity ID, the sign-in address and the certificate, to copy or as a file. It says that nothing is tested, confirmed or required there before the app is added here. The app's page has the same afterwards, open and with "it can be tried now" on the visit on which it was added, later in one line.
- **Reading its metadata** fills the fields and says in sentences what was found, before anything is saved. What it does not say leaves the form as it was filled in. `readTheirs` and `OurKey` are shared with the forms of the templates.
- **The same id** is asked about as soon as it is known, with neither answer chosen, and once more right before the app is added: `GET /apps?saml_id=` is new for that. An answer belongs to its id and goes when that is changed.
- **Six settings under Advanced.** As usual an app is told the address as `email` and the name as `name`. The number that an app's metadata has for an address is shown, and kept as long as the address is the same.
- **Hallkeep's own values in a field of the app** are named as such.
- **For all pages:** a problem that no field is about says its reason. Before, "One thing is wrong with it" stood there alone.

**Tried:** an app that python3-saml makes was added by the text of its metadata, by the link and by hand, and the same person got in each time (`console-saml-real.spec.ts`, which `scripts/test-saml` runs). At 360 and 1440 px, light and dark, by keyboard and with axe (`console-saml-any.spec.ts`). Eight deciding lines were broken one at a time, and a test was red for each.

**Not checked:** Firefox and WebKit, also for saving the certificate as a file. A service on the internet.

**Left:** the name typed in the picker is lost when the page is loaded again, unless it was changed in the form, as with any app with OpenID Connect. The API says of a list of addresses that one of them is none, and not which; the console finds that out by itself.

## Result of 32g-2

Built 2026-12-28. The page of an app with SAML says how it stands, and how it is connected is changed there.

- **The first line** comes from the log: nobody was sent there, who was last and when, or that a sign-in stopped here, with why. The log is of this organization alone, so the line speaks of its people alone, and says nothing of another one that has the app too. It never says that somebody got in, since the app does not tell. Then the way to open it.
- **Advanced is a form,** with the fields of adding. Its one button is "See what this does". That asks the check and shows corrections; the button that saves stands under them and says what it does.
- **What was looked at is what is saved.** Whoever types on, or whose app was changed meanwhile by somebody else, looks again. When people would be called something else, or would wait for somebody's word, a tick comes first.
- **Another account:** the page names each app with the same id, and of which it was said (`same_saml_id` in `GET /apps/{app}`). A new address ends that word, so the look offers to say it again.
- **Its metadata read again** fills the fields and saves nothing. What people are called stays as it is unless the metadata says it, and certificates that the app has stay by their fingerprints.
- **"Was somebody in Notes before?"** shows who has an ID from before, and the command that gives one. It says that this counts only where the app knows people by their name ID.
- **A refused name** names both ways on, with the whole command. Before, the console left the requests out of such a text and nothing of the way was left.

**Other than on paper:**

- `same_saml_id` stands in the place of `other_accounts`: one list says who has the same id and of whom it was said.
- A request in the app's name that was refused after somebody had been sent there is one folded line without colour. Anybody can write such a link.
- The sentence on apps that know people by an attribute stands with the IDs from before, always, and not beside the attributes.

**Tried:** `console-saml-change.spec.ts`, at 360 and 1440 px, light and dark, by keyboard and with axe. Eight deciding lines were broken one at a time. One was held by nothing, the colour of a stranger's request; it has a test now, and each of the eight is red.

**Not checked:** Firefox and WebKit. A change against an app that others make, as python3-saml. The whole browser suite: only the tests of apps, the picker, the log and the settings ran.

**Mended after its review:** the number of people whom an app knows, which somebody ticks before the kind of name is changed, was only of those who came since the app has the id of now. An app that got another id knows the others still, so all are counted, by the console, the command and the API alike.

**Came with 32g-5:** "See what Notes would be told of you", and "nobody was sent there since its certificate was changed".

## 32g on paper

Written 2026-12-28, before anything was built. It stands on the page that adds the ten apps of a template (`35-saml-console`) and on explaining and trying (32f). Names in the drawings are made up.

**What somebody can do today** in the console: add an app of a template, see how it is connected, turn it off, remove it. An app that nobody has a template for, a change, somebody's id from before and another certificate need the command.

**Three rules carry it**

- **What Hallkeep cannot see, it says.** By SAML no app tells whether it let somebody in, or which certificate it has. No page says "it works".
- **Before a yes stands what it does to people,** in numbers where the API has them. The check (`saml/check`) says it, not the console.
- **The word SAML stands where somebody has to find it in the app or choose by it:** the picker, the title of this form, Advanced. Everywhere else the pages speak of signing in.

### Adding an app that nobody has a template for

The picker gets a line under "Any app with OpenID Connect": **"Any app with SAML"**, "For an app that asks for a certificate, an ACS URL or an entity ID." Whoever searches for a name that is not known is offered both.

The order is that of the templates, since many apps show their own values only once they have ours. Nothing has to be done in it: the second part can be filled first.

```
 Add an app with SAML                                  Choose another app

 1. Put these into the app
 Look in its settings for single sign-on, SSO or SAML. Many ask for one
 address and find the rest there:
   Metadata address    https://login.example.com/saml/0193...     [Copy]
 v It asks for them one at a time
   Entity ID, issuer   https://login.example.com/saml/0193...     [Copy]
   Sign-in address     https://login.example.com/saml/.../sign-in [Copy]
   Certificate         -----BEGIN CERTIFICATE-----  [Copy] [Save as a file]
 Does it show you nothing of its own until these are in? Then begin here.

 2. Tell Hallkeep about the app
 What you type here is kept while you are in the app.
   What is it called?            [ Notes                                ]
   Its metadata: the link, or the text of the file
                                 [ https://notes.example.com/saml/meta  ]
                                 [ Read it ]
   No metadata? Type these two. The app shows them beside its SAML settings.
   What the app calls itself     [                                      ]
     Also called entity ID, audience or issuer.
   Where it takes answers        [                                      ]
     Also called ACS URL or reply URL.                    + Another address
   What does it know people by?
     (o) Their email address. Most apps do.
     ( ) An ID that never changes. For an app that asks for "persistent".
     This decides who somebody is there. Changed later, the app takes them
     for somebody new.
   Who can use it?               [x] Me, Kim   [ ] Clinic managers
 > Advanced   6 settings, all as usual
 [ Add Notes ]   Cancel
```

**After "Read it"** the fields are filled, stay open to be changed, and above them stands what was found, in sentences:

```
 Read from notes.example.com. Nothing is saved yet.
   It calls itself https://notes.example.com.
   People are sent to https://notes.example.com/saml, with who they are.
     Look at this address: is it your app?
   It asks for an email address.
   It says that it signs its requests. Hallkeep does not check that unless
   you say so under Advanced.
```

| What can be there instead | What it says |
|---|---|
| It does not say which kind of name it wants, or wants one that Hallkeep does not make | The note of the API (`saml_name_format_not_said`, `_not_made`): what happens then, and what to set in the app |
| The link cannot be read | Why, and "Open it yourself and paste what is there, or type the two values below." What was typed stays |
| What was pasted is Hallkeep's own metadata, or its own address or id stands in a field | "This is Hallkeep's own. The app has one like it: that one belongs here." Those are the two that people mix up |
| Another app is at that address already (`saml_address_taken`) | "Notes is here already." with a link to its page |

**The id is there already.** Asked when metadata was read, and when a typed id is that of another app. Until it is answered nothing is sent, and neither answer is chosen beforehand:

```
 Slack calls itself the same: https://slack.com. Which is it?
   ( ) The same account. Whoever has a name in one is the same person in
       the other.
   ( ) Another account there, with people of its own, such as a second
       workspace. This cannot be taken back.
```

**Advanced,** the same six in the page of the app: what else it is told of people (as usual their address as `email` and their name as `name`, since some apps refuse an answer that says nothing more than who it is), which parts of the answer are signed, whether its requests have to be signed, whether people get in also where it asks for more than they have, where people open it, its short name.

**Then its page opens,** with "Notes is added. Now try it."

### The page of an app that is there

```
 Notes                                                  notes.example.com
 Nobody has been sent to Notes yet.
 [ Open Notes ]   See what Notes would be told of you

 > Put these into Notes                      what stands in part 1 above
 Who can use it            Only you, so far.            Let someone in ...
 > Was somebody in Notes before?             2 people have the ID they had
 What happened lately
 > Advanced                                  14 settings, 1 not the usual
```

**The first line says the state,** and never more than is known:

| When | It says |
|---|---|
| Nobody yet | "Nobody has been sent to Notes yet." |
| Somebody was | "Kim was last sent to Notes, today at 10:12. Only Notes knows whether it let them in." |
| The last one was stopped here | "The last sign-in to Notes stopped here, today at 10:12." with why and what mends it, as 32f explains it. This line has the colour |
| Another certificate since | "Nobody has been sent to Notes since it got the new certificate." |
| Off | As every app |

"See what Notes would be told of you" is the page of 32f (`/saml/ORGANIZATION/try/APP`). It sends nothing.

**Advanced,** first what is changed most:

```
 How Notes is connected (SAML)
   What it calls itself          https://notes.example.com
   Where it takes answers        1  https://notes.example.com/saml     Remove
                                 + Another address
   What it knows people by       Their email address                   Change
   What else it is told          email   from  their address           Remove
                                 name    from  their name              Remove
                                 + Something else
   What is signed                Both the answer and what it says of the person
   [ ] Its requests have to be signed
       Only for an app that sends them by redirect. Slack, for one, posts
       them: with this on, nobody would get in.
       Its certificates          none                        + A certificate
   [ ] People get in also where it asks for more than they have
       For an app that cannot be told to ask for less. If it asks for a
       second step, people get in without one, unless your own rules ask.
   Read its metadata again ...   fills this form, and saves nothing
 [ See what this does ]
 What every app has              as it is today, and at the end off and remove
```

- **Fields of ours stay the same as in adding,** one component for both. Whoever may not change apps reads the list as it is now.
- **Rare ones** (the number of an address, "within" and "meant for" of a name) stand behind "More about this" at their line, open when they are set.
- **"Another account there"** is a line under what it calls itself: "Slack 2 calls itself the same, and it was said that they are two accounts." or, when it was not said, the offer to say so.
- **Told by an attribute:** an app that finds people by one of its attributes takes nothing from an ID from before. The page says it beside "What else it is told" as soon as somebody has such an ID.

**"See what this does"** asks the check and shows corrections. Only then is there a button that saves, and it says what it will do:

```
 What it knows people by      -Their email address-   An ID that never changes
 14 people whom Notes knows would be called something else there from now on.
 Notes may take them for somebody new, or for whoever has that name already.
 2 people keep the ID that they were given by hand.
 [x] I have looked at who is in Notes
 [ Yes, call people by an ID that never changes ]   Leave it as it is
```

```
 Where it takes answers       -https://notes.example.com/saml-
                               https://notes.example.net/saml
 The word ends for 2 apps that they are other accounts. 14 people have a
 name that somebody else has there, and each waits until somebody says
 whose it is.
 [ ] It still is another account there
 [ Yes, send people to notes.example.net ]
```

A change that does nothing to people has the corrections and the button, without a tick. An id that cannot be changed (`saml_id_fixed`) says why and what to do first.

### Somebody was there before

An app knows people by a name, so whoever was in it under another one is somebody new after the change. This stands under who can use it, closed until it is wanted, on the page of every app with SAML.

```
 Was somebody in Notes before?
 Notes knows people by their email address. Whoever was in it under another
 name keeps what they have there only if Hallkeep says that name.
   Robin Reyes      robin.r        Take it away
   Sam Okoye        s.okoye@old.example.com       Take it away
 Who?               [ Alex            ]
 Their ID in Notes  [ alex.k          ]   As Notes shows it, letter for letter.
 [ Give Alex this ID ]
```

| What the API answers | What stands there |
|---|---|
| Nothing against it | Before the yes: "Hallkeep has never heard of alex.k. Look in Notes whose it is: Alex gets in as that person, with all that they may do there." |
| It was somebody's (`saml_person_id_was_taken`) | "alex.k was Robin Reyes's in Notes. Alex gets in as whoever Notes knows by it." and "Yes, give Alex what was Robin's". Sent again with `was`. All who had it are named |
| It is somebody's here (`saml_person_id_taken`) | Whose, with a link, and "Take it from them first." |
| Somebody's of another organization (`saml_person_id_elsewhere`) | "Somebody whom you cannot see has this ID in Notes, so nobody here can be given it." On an app that others use it also says that their admins cannot do this yet |

**Taking it away** says what they are called from then on. Whoever has left stays in the list and is marked so.

**Stopped because of a name** (`saml_name_refused`): counted among what stopped people lately, found by the number that somebody quotes, and explained with two ways on. "It is the same person" opens this form filled in. "It is somebody else" opens it empty, for an ID of their own.

### Changing the certificate

There are two, and people mix them up. **The app's own,** with which it signs its requests, is under Advanced on its page: add the new one, and remove the old one once the app uses it. **Ours,** which every app trusts, is a line in Settings, "The certificate that apps trust", once there is one.

**Today all apps change at once.** Most apps hold one certificate. So with five of them, from the moment of the change nobody gets in to any until somebody has been in the settings of each. The proposal is a small change below the console (32g-4), so that **each app changes by itself:** Hallkeep begins to use the new key, and every app that is there stays with the old one until somebody says that it has the new certificate.

```
 Settings, The certificate that apps trust
 It is good until 28 December 2031.
   5 apps trust it: Figma, Linear, Notes, Slack, Zoom
   Fingerprint 3F:A2:...                          [Copy] [Save as a file]
 Change it when it ends soon, or when somebody may have the key.
 [ Make a new certificate ]        Nobody notices: each app stays with the
                                   old one until you change it.
 Somebody may have the key ...
```

```
 2 of 5 apps use the new certificate
   Figma    the new one, since today at 10:12              Back to the old one
   Linear   the new one, since today at 10:20              Back to the old one
   Notes    the old one                                    [ Change Notes ]
   Slack    the old one                                    [ Change Slack ]
   Zoom     the old one. Nobody can use it                 [ Change Zoom ]
 An app that is added now gets the new one.
 The old one ends on 9 February 2027.
```

```
 Change Slack
 1. Stay signed in to Slack as its admin, in another window, until you have
    tried it.
 2. Put this certificate into Slack.                 [Copy] [Save as a file]
      It takes two: put it beside the old one. Nobody is shut out.
      It takes one: put it in place of the old one. From then until step 3
      nobody new gets in. Whoever is in stays in.
      It read the metadata address: it may have the new one already. Look.
 3. [ Slack has it: use the new one ]
 4. Open Slack, and see that it lets you in.   It does not: back to the old one
```

**When all have changed:** "All 5 apps use the new certificate. Take the old one out of each app that has both, then end it here." The button is "Yes, end the old one", with "There is no way back to it."

**Somebody may have the key.** Whoever has it can come in to an app as anybody, for as long as the app trusts the old certificate. Ending the key here does not stop that, and the page says so first:

```
 Somebody may have the key
 With it they can sign in to these apps as anybody, until the old certificate
 is out of the app. Only you can take it out, in each app:
   Figma, Linear, Notes, Slack, Zoom
 [x] I know that nobody gets in to these 5 until each has the new one
 [ Yes, change all 5 now and end the old key ]
```

After it the list above stands there, with "Take the old certificate out of each of these apps". Nothing is ticked: Hallkeep cannot see it, and ticks that one browser keeps would tell another admin that nothing was done.

**The old key does not open** (`saml_key_closed`): nobody gets in as it is, so this is the same page, without the question about somebody else.

**On Home,** among what is to do, for whoever may change apps, with a link to the page:

| When | It says |
|---|---|
| 60 days before the end | "The certificate that 5 apps trust ends on 9 February 2027. From then on, those that look at the date let nobody in." |
| A change that was begun, 7 days later | "3 apps still use the old certificate." |
| The key does not open | "Nobody can sign in to 5 apps: the key that they trust does not open." |

### What waits for a yes

Whoever does it by hand signs in again first, where the table under "In parts" says that it waits. The console has that window already. What an agent asks for stands on Home and on the approval page, as today.

| New here | An agent waits |
|---|---|
| Begin with a new key, every app staying with the old one | never: it changes nothing for anybody |
| One app uses the new certificate, or goes back | as soon as somebody was given it |
| All at once | as today: when any was given to somebody |
| End the old key while an app still uses it | refused, with which ones they are. "All at once" is the way |

### What is missing below the console

| What | For | Lines, about |
|---|---|---|
| `GET /apps?saml_id=` | The question about another account when the id was typed | 40 |
| `other_accounts` in an app's `saml` | Of which others it was said | 60 |
| `apps_stay` and `app` with `POST /saml/keys/{key}/sign`, `apps_staying` in `GET /saml`, the same by the command, the log and the approval | Each app by itself. Built: "Result of 32g-4" | 500, and migration 0066 |

A file does not say which key an app has: it is a step on the way and not how things are to be.

### The cut

Lines are without tests and are guesses. Each part can go to `main` alone.

| Part | What | Needs | Lines, about |
|---|---|---|---|
| **32g-1 Adding** | The picker's line, the form, metadata, the question about another account, `saml_id` | `35-saml-console` | 800 |
| **32g-2 The page** | Its first line, Advanced as a form, "See what this does", the app's own certificates, `other_accounts` | 32g-1, 32f | 1,200 |
| **32g-3 Somebody was there before** | The list and its form, a refused name in what happened and under a number. **Not now** (below) | 32g-2 | 700 |
| **32g-4 Each app by itself** | The key of an app, by the API and the command. No console | nothing; can be built now | 500 |
| **32g-5 The certificate** | The line in Settings, the page, Home | 32g-4, 32g-2 | 900 |

The ticket's row says 1,200 for all. This is about 4,100: the page of the ten did not have to change anything, and changing is most of this.

**Taken from `35-saml-console`,** with no second one made: `EnterThere`, `TheirSide` with `theirs.ts`, `BySaml` as the page that is extended, and from `adding.tsx` who can use it. `AddBySaml` stays for templates. From the kit: `Advanced`, `Values`, `Form`, `Confirm`, `CopyButton`, and the corrections of a plan.

### Tests that come first

- In a browser, against the running program and the app that python3-saml makes: added from its metadata, from its address and by hand, and the same person gets in each time.
- Each row of the tables above that the API can answer is seen in the page once. The sentence is the API's where it has one.
- Nothing is saved by reading metadata, by "See what this does" or by leaving the page.
- Two apps, one certificate each: the first is changed, and a person gets in to both before, between and after. The same for the way back. An app that still has the old one keeps the old key from being ended.
- An admin of an organization that the app is only open to sees neither the connection nor anybody's ID.
- 360 px, light and dark, the keyboard alone, axe.

### Decided by the lead, 2026-12-28

1. **Each app by itself is built, and first** (32g-4). It touches keys and who gets in, so two read it.
2. **32g-3 falls away for now,** to keep this small: agents and the command do most of the setting up. The page of an app shows who has an ID from before, with the command that gives one, and a refused name names both ways on, with the command. The drawing above is the spec if it is wanted (a row in `later.md`).
3. **The rare settings are shown and kept, and not changed on the page:** the number of an address, "within" and "meant for" of a name. The command stands beside them.
4. **No ticks that one browser keeps** after a theft.
5. **Agreed as drawn:** what stands first after a theft; the question about another account without an answer chosen; `email` and `name` as usual; `GET /apps?saml_id=`; `other_accounts`.

**In this order:** 32g-4, 32g-1 once `35-saml-console` is in, 32g-2 after 32f, 32g-5 last.

## Result of 32g-4

Built 2026-12-28. An app goes over to another key for SAML by itself; the others notice nothing.

- **Begin:** `hallkeep saml sign-with KEY --apps-stay` (`"apps_stay": true`). New apps get the key, and each app that is there is answered with the one from before. **One app:** `--app APP` (`"app"`), there and back. **Neither:** every app at once, as before; that is the way after a theft.
- **Which key is an app's** is kept in `saml_apps_staying` (migration 0066) and not at the connection: whoever opens an app holds that row, and could keep an admin waiting. The row names the key, so the database itself refuses to end a key that an app stays with.
- **There is one way to a signer,** and it asks for the app. When the app's own key does not open, nobody gets in to that app; the other key is not put in its place.
- **A key that has signed nothing yet** cannot be one app's (`saml_key_not_begun`): new apps would still get the old one.
- **What waits for an agent:** beginning never does; one app does once somebody was given it, and so does all at once.
- **Files say nothing of it:** it is a step on the way.
- **With the whole key ring lost** and apps on both keys there was no way out: the old key could not be ended, and no third one be made. So where neither opens, the one that signs may be said for all. Then the other can be ended (`docs/signing-key.md`).

**What an app takes from metadata with both certificates.** While an app stays, both are named, the one from before first.

| App | What it does | Then |
|---|---|---|
| SimpleSAMLphp 2.5.6, mod_auth_mellon 0.19.1 | read our metadata and take either certificate | the command is all; nobody is out at any step. mellon needs a reload to read it |
| GitLab CE 19.7.0 | reads no metadata: both by hand as `idp_cert_multi` | nobody is out |
| the same with room for one (`idp_cert_fingerprint`) | | out from the moment it has the new one until the command |
| one that reads metadata again by itself and keeps only the first (none was found) | works while it stays, and is out once it goes over, until the old key ends | last of all, with the certificate by hand |
| passport-saml-metadata 5.0.0 with node-saml, as it comes: reads metadata again and keeps only the last | out once it reads it with the new key ready, while it stays, and after all went over; in once it went over by itself | first of all, with `--app`, or `multipleCerts: true`: then it is in throughout |

The two lines on GitLab are what `tests/browser/saml/gitlab.spec.ts` asks for. It passed for this branch on GitHub's machines, all eight in 12.6 minutes.

`scripts/test-saml-apps` goes through it with each: before it was told of anything, with both, over, back, and over again; the old key is not ended while an app stays.

**With 32f joined:** it names the apps that need the new certificate, before the yes and after it. Those are now the ones that change by it, and that somebody was given: none with `--apps-stay`, that one alone with `--app`, and with neither all that are not answered with the key already. What 32f measures of an answer is signed with the key of the app. Trying (32f, part two) asks for that key too, so it shows the certificate that the app really gets.

**With the end of an organization joined (40-3):** 0066 makes the two policies for its removal, and `saml_apps_staying` goes before the connections and the keys.

**Not checked:** an app that keeps the first certificate only, for want of one.

## Result of 32g-5

Built 2026-12-28. Another certificate for SAML is gone over to in the console, app by app, or at once when somebody may have the key.

- **A line in Settings,** "The certificate that apps trust", once there is one: until when it is good, how many apps still use the old one, or that it does not open. Where that cannot be read, the other settings are shown without it.
- **The page** follows how far it is: one certificate; a new one that nothing uses yet; some apps on each; all on the new one. "Make a new certificate" makes it and begins with it while each app stays. If that stops halfway, the page offers to go on or to take the new one away.
- **Each app** has its steps, the certificate, and "Slack has it: use the new one". Then the way to open it, and the way back. The old one can be ended once no app uses it.
- **Somebody may have the key:** first what they can do until the certificate is out of each app, with the names, then a tick, then all at once. If it stops halfway, the page says that the old key is not ended, also to whoever comes later, and the button goes on from there. It never makes a third key. In the end it names the stolen certificate by its fingerprint, also when the answer to its end was lost, and every app, since that certificate has to come out of each, and those that have to get the new one.
- **The key does not open:** the same without that question, and nobody is offered to begin while the apps stay with it.
- **On Home,** for whoever may change apps: a certificate that ends within 60 days or has ended, the old one too as long as an app is answered with it, a change left for 7 days, a key that does not open. The worst alone is said.
- **The first line of an app's page** says when nobody was sent there since its certificate was changed. It is from the log: the app's own change, or one of all apps at once.
- **"See what Notes would be told of you"** leads from there to the trial of that app (32f, part two). It is shown to whoever may read the log, as the trial itself asks, and also to those without access.

**Other than on paper:**

- **The new one is the one that was made later,** also when the command turned all apps back to the other. Then the page offers to begin with it once more, or to take it away.
- **"Nobody can use it"** speaks of this organization alone: "Nobody of Northwind Dental can use it". An app can be open to people of others, and that is not told.
- **"5 apps trust it"** is "5 apps are answered with it. An app that does not have it lets nobody in. One that still has an older one trusts that one too." So it is true also for whoever comes after all went over at once.
- **The old certificate stands beside the way back,** since an app that takes a single one has the new one in its place by then.
- **What was refused or failed** stands at the top until the next press, since its button is gone when something else was done meanwhile.
- "Nobody notices" is not true of every app. One that reads our metadata again by itself and keeps only the last certificate (passport-saml-metadata 5.0.0, as it comes) is out as soon as a new one is there. The page says so beside the button and after it, and to change that one first.
- After all went over at once, "Take the old certificate out of each of these apps" stands there for that visit alone, since Hallkeep cannot know whether it was done. Whoever comes later finds the certificate under "Ended here" (the second round, below).
- When there are two and the new one's key may be taken, the old one is ended first, and then the same is offered for the new one.

**Tried:** `console-saml-certificate.spec.ts`, with two apps and real sign-ins to one of them: the certificate in each answer is looked at before, between, after and on the way back. 360 and 1440 px, light and dark, by keyboard, axe. Twenty-six deciding lines were broken one at a time, and each is red. One was held by nothing at first, that every app is read and not the first 200; its test made apps that no list shows.

**Not checked:** Firefox and WebKit. Of the browser suite, all walks of the console ran, and nothing else. A real app that others make: `scripts/test-saml-apps` does that for the command.

**Left:** an app that stayed with a key, when all others are brought back to that key by the command, is told as changed though it was not.

## Result of the certificate's page, second round

Built 2027-01-02. Nobody is led to end a certificate without reading which apps stop.

- **One that does not open can be ended here,** whichever of the two it is, or both with one button when the key ring is lost. A question comes first: which apps let nobody in until they have the other certificate, and that an ended one does not come back when the key ring is found. One that opens again by then is not ended.
- **The only one that opens is not ended,** as far as the page can know when it reads the keys again, right before the end. That is so for "End the old certificate", for "Go back to one certificate" and after a theft. One past its end is the exception: no app can go over to it, so with the new one not opening both go, and the question says so.
- **Each end is for the apps that were read.** Before anything is changed, the keys and every app are read again. One that was added, or put on another certificate, stops it, and nothing is done. A tick is for the apps that it named.
- **Apps go over one by one,** also after a theft: first every app stays, then each that was named goes over, then the old one ends. One that was added in that very moment stays, the API refuses the end, and the page names it and asks for a tick.
- **An old one that does not open and that no app is answered with** is not told as if all were well: after the ring was lost no app has the new one yet, so the page shows it and says that an app without it lets nobody in.
- **What is said afterwards** is chosen from how it is then. Where somebody did more meanwhile, it says that more was changed.
- **"Go back to one certificate"** is there as long as no app uses the new one, and the page says so before a new one is made. It also says that an app into which the new one was put in place of the old one needs the old one back. An app that was added with the new one is not offered the old one. Whoever has no access to an app is told to ask somebody who has.
- **What a certificate is for,** and what other apps call it, stands on the page. An app's name leads to its page.
- **Ended here** lists the last five that were ended, from the log, for whoever may read it: when, and the name in the certificate, which has the id of its key. The fingerprint is there only when the log has it, which is once the key began to sign as the second one. The organization's first key never did. The log does not say that it was a theft either, so what stands there is true of both.

- **After a theft** the page says to end the sessions in the apps themselves, and its words are those of the page for an outside login's certificates: "Somebody else may have its key".
- **The API's note** on a key that signs and does not open no longer says that nobody can sign in to an app with SAML while apps stay with one that opens. It names those, and what it says to do puts none of them on the lost key. The notes on the apps that stay do not either.

**Not closed:**

- A key that stops opening between that last reading and the end: the API ends the other one.
- When the one that signs is past its end, apps go over to it all at once, so one that was put back in that moment goes too.
- When the new one does not open, the old one is past its end and apps stay with it, neither can be ended as long as those apps are there. The best is that the key is mended. If it is lost for good, the way out is to remove the apps that stay, to end both here, and to add those apps again and give them to people again. The page says so, and has no button.

**What the page says in each state** comes from one place, `stateOf` in `keys.ts`, and a test goes through all of them. With two certificates:

| | The page says |
|---|---|
| Both open, no app on the new one | How many are on it, and the way for each app. |
| Both open, some or all on the new one | Also the new certificate, and that an app that is answered with it and does not have it lets nobody in. |
| Turned back, some or all on the old one again | The same of the old certificate. With some still on the new one, both stand there. |
| The old one does not open | Which apps nobody can sign in to, or that none is answered with it. How many are on the new one, which stands there, and that one without it lets nobody in. It can be ended. |
| The new one does not open | The same the other way round. If it signs, also that nobody gets in to an app that is added now. |
| The new one signs and does not open, the old one is past its end, no app on it | That no app can go over to the old one. Both are ended with one button. |
| The same, with apps on the old one | No button, and the way out above. |
| Neither opens | That nobody can sign in to any of them. Both are ended with one button. |

In none of them does it say that all goes on as it was. Hallkeep cannot know which apps have a certificate, only which it answers them with. So where a press ends what an earlier one began, it names the apps of this visit and says it of every app that does not have the new one.

**Tried:** each of the faults in the running console before it was mended. The deciding lines of `keys.ts`, of the page and of the API's note were broken one at a time in both rounds. What lived got a test, but for one line that changes nothing. A press that stops before the last of three apps, and is ended after a reload, is a walk, and so is an app that is removed halfway.
