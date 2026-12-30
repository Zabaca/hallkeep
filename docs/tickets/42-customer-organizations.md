# 42. The customers of an app, as organizations of their own

**Outcome:** a business that signs up to an app invites its own colleagues, sets its own rules, and never needs the app's makers for it.

**Read:** ADR 0002 with its amendments; result of 14.

**Owns:** its modules in `signin`, `store`, `api`, `console`; refusals R17, R19 as far as they are changed.

## Build

- **Made by the app** through the API (with a field for the app's own id for it, never a chosen id) or by the first person who signs up. It gets the app opened to it.
- **What an app may do in such an organization** is written down in one table: what it needs to work, and never sign-in methods or who its owner is. It ends when that organization ends the app.
- **Their own admin pages,** in the console, with only what a customer's admin needs, in the app's look; a link into them that an app can put in its own settings.
- **Signing in** with several organizations: choosing one, remembering it for the app, `organization` in the request and in the tokens, switching without signing in again when the rules allow it.
- **A domain that was proven** (by a DNS record) lets new people with such an address join, if the organization says so. Proving one does not take over people who are here already, and says nothing about them.
- **Whoever changes something at a customer asks the door again, inside its own transaction.** What `decide_for_customer` said was true at one moment. So the change enters the customer, waits for it as every change does, and then asks the same questions once more: is the key still good, does it name the app, was the opening made for the app, is the app on, has the customer not ended. Test: while the change waits, the key is ended, the app closed there, the app turned off, the customer ended. Each time it is refused and nothing is written, also not in the log.
- **The page on which an owner ends their organization.** The rest is there (40-3, [ADR 0002](../adr/0002-everything-belongs-to-an-organization.md)): the route, 30 days in which the operator can bring it back, the removal. The page offers the export and the audit log first, says how many other organizations lose an app with it (`Store::who_loses_apps_with`), that its people stay and that accounts in apps are not closed, that somebody who belongs only here can begin elsewhere as somebody new meanwhile, with the same address and when they are not signed in, and is then here as two people, says until when it can come back and who can do that, and asks for the short name.
- **An app's own server makes customers by itself** only after a person has said so once for that app: the switch in 41, built by whichever of the two builds the route.
- **The page for a yes to a new customer** says that the customer is not made yet, and of which organization its owner can change everything: of the new one, and not of this one. The request keeps the id of the customer to be made, so that the yes makes what was shown.
- **Whoever was ended at a customer stays out by every way that asks no admin there:** an invitation by the app's key is refused for an address that somebody left with (`Tx::who_left`), since the key speaks for no admin of the customer, and a domain that was proven brings none of them back. A test for each.
- **An offer cannot dodge a no** (review of 14): an organization that offers an app can take the offer back and make it again, so that a refusal of the one that was seen answers `offer_not_found` and no day without offers begins. Once others than the operator can make organizations, a refusal of an offer that was taken back a short while ago counts too.
  - **Built (42a, 2026-12-28, migration 0053).** What is taken back is kept for a day for the organization that it was made to (`offers_taken_back`, written by the database, whichever way it is taken back). Accepting it answers `offer_not_found`; refusing it counts as any no does. It is in no list, so it takes its id: the one that was on a page or in a command.

## Done when

The example app of 46 runs with two customers whose people overlap in one person, and the walking tests pass from each side and from the app's maker's. The app's key tries every route in a customer's organization and the table is what it finds.

## On paper (2026-12-28, agreed)

By reading `40-customer` at d27a4dfb. **(Owner)** marks what is the owner's to choose; the proposal beside it is what gets built if nobody says otherwise. Agreed the same day, with five things that are written in below. 42b is built first, then 42a. Where this differs from "Build" above, this is newer.

### 1. What an app's key may do at a customer

The routes are new ones, under the app. So no route that is there now changes what it answers, and what an app's server does stands in one place in the description. Below, `…` is `/api/v1/organizations/{organization}/apps/{app}/customers`, and `{organization}` is the app's own.

| Route | Who | What it asks |
|---|---|---|
| `GET …` (with `?their_id=`) | whoever may read in the app's organization | the usual door; its own openings |
| `POST …` with `title`, `owner`, `their_id` | whoever manages its apps; an agent as section 2 says | `make_customer` |
| `PATCH …/{customer}` with `their_id` | whoever manages its apps | its own opening |
| `GET …/{customer}` | a key that names the app | `SeeTitle` |
| `GET …/{customer}/people` | the same | `SeeAccess`: who can open the app there, with their roles in it, and whether by their own name or through a group; the invitations that carry the app and wait |
| `POST …/{customer}/invitations` with `address`, `role` | the same | `InviteMembers` and `ChangeAccess`: a plain member, who has the app on accepting |
| `PUT …/{customer}/people/{membership}` with `role` | the same | `ChangeAccess` |
| `DELETE …/{customer}/people/{membership}` | the same | `ChangeAccess`: what was given to them by name. What comes through a group of the customer is refused in words that say so |

**Every other route** answers `organization_not_found` (404) with the customer as its organization, as now. On these, in the words of 40-2: `key_not_of_app`, `customer_not_found` (not there, not made for this app, closed or ended, all alike), `customer_app_off`, `not_permitted`.

**What the key is told of a person:** the membership, the name, the id that the app gets for them at sign-in when there is one, and the address by the rule of `Tx::profile` (R43), never the written one. It has to be what the customer read before it joined: the sentence "<the app's organization> sees who here uses <app>" stands on the first owner's invitation too, built with 42c and not later. A person at the app's organization reads none of this: the door takes a key. But whoever may read the report on somebody who leaves the app's organization reads there which of its apps that person is a customer of as well, and nothing else (ticket 34).

**An invitation by the key.** For somebody who belongs there already, it gives them the app and answers alike. For an address that somebody left with it is refused (`Tx::who_left`), since the key speaks for no admin there. The key reads that an admin there invites them, and not that they left: the maker need not learn who left a customer.

**The invitation has to carry the app.** As 40-2 has it, neither the first owner nor whoever the app invites can open the app after accepting. So an invitation gets the app, and a role in it, that accepting gives, if the app is still open there.

**Letters that an app's key causes at a customer count for the app's organization,** also at customers who signed up by themselves. Otherwise a maker's server that was taken over has a day's letters for each customer there is.

**In the customer's log** these say that the app did them ("Notes invited ..."): a field on `invitation_made`, `access_given` and `access_taken`.

**What holds the table to the code.** `AT_A_CUSTOMER` in `crates/hallkeep/tests/api.rs` lists these routes with their line of `ForCustomer`, and a test fails when a route with `{customer}` in its path is missing there, or a line of `ForCustomer` has no route. Each is tried with a key of each role, a key that does not name the app, a key of another app, and at an organization that was not made for the app, has closed it or ended, and with the app off; the customer's rows are the same after each refusal. What writes asks again in the transaction that holds the customer (`change_for_app`, beside `change`). The store's functions take `&ActingForApp` and nothing else.

#### 42d, agreed (2026-12-28)

Where this differs from what is above, this is newer. The routes of the key, under `…/{customer}`; the three of the maker are 42c's and go by the usual door.

| Route | `ForCustomer` | What the store does | Answers | The customer's log | Needs of 42c |
|---|---|---|---|---|---|
| `GET …` | `SeeTitle` | reads the customer as the app sees it | id, title, `their_id` | nothing | `their_id`, the path |
| `GET …/people` | `SeeAccess` | reads who can open the app there | members with their roles in it, by name or through a group; the invitations that carry the app and wait | nothing | the invitation that carries the app |
| `POST …/invitations` | `InviteMembers` and `ChangeAccess` | invites to the app | the invitation, or the same shape for a member | `invitation_made` with the app | the invitation that carries the app and a role |
| `PUT …/people/{membership}` | `ChangeAccess` | gives the app | the person as `GET` shows them | `access_given` with the app | the path |
| `DELETE …/people/{membership}` | `ChangeAccess` | takes the app, and ends the sign-ins that rest on it | 204 | `access_taken` with the app | the path |

The same refusals for all five:

| Who or where | Code | Status |
|---|---|---|
| No key, or one that is none or ended | the usual refusals of a key | 401 |
| A person's session, also the owner's, before the customer is looked at | `key_not_of_app` | 403 |
| A key that names no app, or another app of the same organization | `key_not_of_app` | 403 |
| A key of another organization | `organization_not_found` | 404 |
| A customer that is none, another app's, not made for this app, closed or ended, all alike | `customer_not_found` | 404 |
| The app turned off | `customer_app_off` | 403 |
| A role of the key that does not allow the line | `not_permitted` | 403 |
| `PUT`: a membership that is none, or of another organization | `person_not_found` | 404 |
| `PUT`: a membership of this customer that has ended | `their_admin_decides`, as for whoever had the app taken | 409 |
| `DELETE`: a membership that is none, has ended or is of another organization, as for one that has no access | `access_not_found` | 404 |

- **`change_for_app` holds the customer**, as every change there does, and reads the key and the opening again with a share lock on the key's row, so that ending the key waits for the change or the change sees the end. It joins `changes::no_change_is_made_by_someone_who_stands_there_no_more`. It does not hold the app's organization: the maker's admins would wait behind every customer's invitations.
- **The key does not give back what the customer's side took away** (migration 0065). What counts is what comes of it, not which way it went: whoever had the app and has it no more by any act on that side is remembered, whether it was taken by name, they were taken out of a group, the app was taken off a group or the group was deleted, and whether an admin did it, an agent of theirs or a plan. Whoever still has it another way is not. A giving on that side forgets it, by a group too. For a large group it is one statement for all of them, tried with the 100,000 of `scripts/large`. The invitation and `PUT` are then refused, with one code, the same as for an address that somebody left with, and words that fit both ("An admin there has to let them in"). "Given" would be false, and the maker's server would tell people so; one code does not say which it was. What the key took itself is not remembered, and it may give that back.
- **Each letter that the key causes** is a row in the log of the app's organization, with the customer and no address. The letters of a day are counted there.
- **In the customer's log** `system` did it, with the field for the app: the key's agent is of another organization.
- **The test** goes over `AT_A_CUSTOMER`: a key of each role that a key can have, and each row of the refusals, with the customer's rows as before after each. The route table gets a third kind beside those of oneself and inside an organization, one that knows its line of `ForCustomer`.
- **R58:** an app's key that reads or changes more at a customer than the table says; that acts after it was ended, the app was turned off or the customer closed the app, also while that happens; that gives the app back to somebody from whom the customer's side took it; that learns that somebody left.
- **Signing up (41) has the same question.** If the memory is made there first, 42d takes it over.
- **For 42d or 42f:** "My apps" can show two lines for one app, one for each organization that was asked, without saying which.

### 2. The switch

- **Where:** `apps.makes_customers`, off.
- **Who turns it on:** a person who manages the app's organization's apps and signed in lately: on the app's page, or `hallkeep app customers on`. An agent that asks waits for a person, also where the organization lets its agents do without that.
- **The switch speaks only for keys that name the app,** since such a key stands on a server that strangers reach. Every other agent, on or off, goes by what the organization says of its agents.
- **On:** a key that names the app, with the role admin, makes a customer at once, but never under an id that another customer had.
- **Off:** a key that names the app waits, whatever the organization says of its agents. That makes "no app's key makes a customer without a yes" true (a row of `docs/later.md`).
- **Turning it off** changes nothing at customers that are there: the key goes on doing section 1 at them. Requests that wait stay. Anyone who manages the app may turn it off, an agent too.
- **The page for that yes** says: "From then on the server of Notes makes new organizations and invites whoever it names as their owner, without asking you."
- **The page for a yes to one customer** says that it is not made yet, and that its owner can change everything there and nothing here. The kept request holds the id of the customer to be made, written by the server, so the yes makes what was shown.
- **Limits:** the letters of a day, as `make_customer` has them. New: at most 5 new customers a day with one owner's address **(Owner)**. It takes a mail server, since a key for named apps is handed no link.

### 3. What a customer's admin sees

- **Three places:** People, Sign-in, Organization. With one app there is no page of apps: People has, on each row, whether they can open it and with which role. Inviting is one field and one button. Organization has the name, what was done (the log), and ending it (40-3's route, after a download of the log). On a phone the three are the menu, and a row of People opens beside, as everywhere.
- Groups, agents and apps of their own are not in the menu. Their addresses work, and nothing is forbidden that a role allows.
- **Where am I:** the head of each page has the organization's title and, under it, "in Notes". The list of their organizations has the app beside each customer, so that two that are called the same are told apart. The tab of the browser names it too.
- **Another organization without signing in again:** choosing it in that list. **When they have to:** when its rules ask for more (a second step, another way, a newer sign-in), and then the page that is there now (`Barred`) says what, with the button.
- **A link into them:** `/console/{organization id}` or `.../people`. For one that is not theirs, or is none, one page says so. Today it says "no such page" inside the pages of another of theirs.
- **In the app's look:** after 43, a small part of its own.

### 4. `organization` in an app's request and in the tokens

- The request takes `organization`, the id that the claim `organization` gives (not the short name, which an owner may change). It is the `through` that `decide_access` takes now.
- Not an id at all: `invalid_request` to the app, naming the parameter. An id that is not theirs, is none, does not have the app or has ended: the usual refusal, the same for each and in the same time, also with `prompt=none`, where no page stands between.
- The claim stays `{id, name}`. A refresh stays in the organization that it began in.
- **Switching:** the app asks again with another `organization`. No sign-in unless that one's rules ask for one. With `prompt=none` the same.
- **Choosing without it:** as now, the person is asked. `last_chosen` (person, app, organization), which is the person's alone, puts that one first. It is never taken silently (ADR 0007).
- Not for SAML apps or the front check.

### 5. A proven domain: later

A record `_hallkeep.<domain>` in TXT with a value of the organization's own; looked at when an admin asks and once a day; missing three days in a row, it lets nobody new in, and whoever is in stays. Each organization proves with its own value, so two can prove one domain and neither is told. Where two customers of one app let a domain join, whoever has shown an address there is asked which. It needs a library that asks for TXT records.

**It is a part of its own, 42g, after 41 and before 45,** which leans on one. Its look at DNS goes by the program's one way out, with limits as for all that comes from outside.

#### 42g, on paper (2026-12-29)

Where this differs from what is above, this is newer.

1. **An admin of a customer,** under Sign-in, "Your domains", adds `lakeside.example`. The page gives one TXT record to set, `_hallkeep.lakeside.example` with a value of this organization's own that names the server, and "Check now". Refused: an address, a whole ending such as `co.uk`, and every domain of the large mail services, of the list of throwaway domains and of the operator's lines, and what is under one of those.
2. **Found, it reads "Proven", with the day it was last seen.** Not found, it says which: no record there, only other values, or the name server did not answer.
3. **Then, and only if they say so,** "People with an address there can join without being invited", off until turned on. It takes a fresh sign-in, and an agent waits. The log has each: added, proven, joining on or off, the record gone, the domain removed. Beside the switch it says who that lets in: whoever can receive a letter at any address of the domain, also former staff whose address still works.
4. **What it changes:** somebody who signs up at the app with a shown address at the domain comes into this organization, at once. It goes around the yes and nothing else: not around "ended there", the limits, or the maker's domains. It opens no sign-up: where the maker has it off, nobody new comes. Invited, known and belonging there already go as now.
5. **The look:** once a day, when asked, and again after an hour where no answer came. Somebody comes in only while the record was seen in the last 72 hours. So an outage of a day changes nothing, after three days nobody new comes in, and whoever is in stays. Seen again, it lets in again without a new yes. A domain that was sold lets the buyer's people in for at most those 72 hours, unless the admin removes it.
6. **Two organizations may prove one domain,** each with its own value beside the other's, and neither is told. Who has shown an address there is asked which, as among several. It counts for one app's customers only, and a domain is meant exactly, as in 41's part 6.
7. **The question** goes to the machine's own name servers, which are believed, since no signed answers are asked for, asks for TXT of the whole name and nothing else, and is over in 5 seconds with 2 tries. At most 20 records are read, each compared whole. One look a minute for a domain, 30 an hour for an organization, 10 domains in one. Nothing of the answer is shown or written down but found or not.
8. **The library: `hickory-resolver` 0.26.4** (MIT or Apache-2.0), without its defaults: no DNSSEC, no DNS over HTTPS or QUIC, no cache. It brings 13 crates that are not here yet, about 75,000 lines. `simple-dns` (MIT, one crate) only reads and writes messages, so ids, ports, TCP and time limits would be our own code: not that.
9. **Kept:** one table (0090) by organization and domain: the value, when last seen, whether it lets join. It is removed with its organization. R73: nobody comes in by a domain that is not proven now, is another organization's, another app's, or where the organization did not say so.

**In two parts, each of which can go to `main` alone.** **42g-1 proves a domain:** 0090 with the whole table, the four routes (list, add, check, remove), the daily look, and the log's words in the API and the console. Nothing is let in by it, so nothing of point 4 or R73 is there yet, and the lock of point 3 has nothing to lock. **42g-2 joins through it:** point 3's setting, the sign-up page that asks which one, and R73. **42g-3 is the console's "Your domains",** a line of its own under Sign-in for a customer, and under Settings for any other organization.

##### Result of 42g-1 (2026-12-29)

- An owner or an admin adds a domain, sets the record it names, and checks it; a helper and an auditor see the list. Hallkeep looks by itself once a day. The log says when a domain begins to count and when it stops.
- Refused: what is not a domain, a domain that anybody can have an address at, the same one twice, an eleventh, a look within a minute of the last, the 31st in an hour. Another organization's domain is not there for whoever asks.
- A configuration file cannot set a domain up: its value is given when it is added, and the record is set by hand.
- The path says `{own_domain}`, because the list of requests for access has a filter named `domain`.
- There is no command for it: the program's commands are for whoever runs the machine, and an admin of a customer is not that.

##### Result of 42g-2 (2026-12-29)

- **The switch** is `POST` and `DELETE /domains/{own_domain}/joining`. Turning it on takes a proven domain and, of whoever is signed in, a sign-in from the last minutes; an agent waits. The log says it, and says by which domain somebody joined.
- **On the pages:** somebody whose address is at such a domain reads "Your address is at a domain of …, so you join it" before the last button. Where two let them in, a page names both and they choose by a link. A button does what its page showed: where that organization lets them in no more, nothing is done, and the page says that something has changed and where they would come now.
- **Whoever is signed in** shows the address anew before any organization is named, also where the app asks no domain of its own.
- **From the readers of 42g-2:** by a domain, whoever was ended stays out also with something behind a `+` in their address; nobody signed in is offered an organization where the app's own domains do not take their address; an agent turns joining on only with a person's yes, also where agents need none; stopping it goes past a full line.
- **Who goes elsewhere first:** whoever is invited where the app takes people in, and whoever came through an organization that the app named, go as before.
- **Where each makes an organization of their own,** those of the domain stand on "Join one of these, or make your own?", beside invitations. None is chosen for them, also where only one lets them in, and what holds back somebody at another app holds them back here.
- **From the readers of 42g-1:** the record's value names the server that asks (`hallkeep-domain=<host>/<number>`); a look that had no answer is due again after an hour; the machine's name servers are read at each look; what was found is kept only while the domain has the value that was looked for; a key for some apps begins no look.
- **Left:** several copies each ask about every domain that is due. A name server that is silent for thousands of domains slows the daily look, which asks 10 at once.

##### Result of 42g-3 (2026-12-29)

- **A line "Your domains"** stands under "Sign-in" for a customer and under Settings for any other organization, and the box that finds things has "Add your domain". The switch is there only for a customer, with who it lets in said beside it. For each domain: what is known of its record in words, the record to copy, "Check now", letting people at it join or no longer, and "Remove", which asks first.
- Whoever only reads the settings sees the list and the records, and no button.
- **Stopping a join goes past a full line,** as other changes that take a way in away do.
- **The button that turns joining on or off takes no second click of a double click, nor a key that is held,** since the other one stands where it stood.
- **The limit of what is shown:** no signed answers are asked for, so whoever answers in place of the machine's name servers can make a domain look proven. The guide says it.

### 6. The cut

Lines are a guess, with tests. Each can go to `main` alone.

| | What | Lines | Needs |
|---|---|---|---|
| **42a** | A no to an offer that was taken back a short while ago counts: `offers_taken_back`, kept a day. Before strangers can make organizations | 300 | |
| **42b** | `organization` in an app's request, the last one first. Of use today to any app that is open to several | 500 | |
| **42c** | The app's organization makes its customers and sees them (`POST`, `GET`, `PATCH`), `their_id`, the invitation that carries the app, the page for a yes, the command | 1,300 | 40-2 |
| **42d** | The app's key at a customer: the five routes, `change_for_app`, the table and its test (R58) | 1,400 | 42c |
| **42e** | The switch, and the limit for one address, which counts what the five routes of the key do too | 600 | 42c, 42a |
| **42f** | The console for a customer's admin, and the link into it | 1,200 | 40-3 for ending |
| **42g** | A proven domain (section 5) | | 41; before 45 |

**Migrations.** 42a 0053, 42b 0056, 42c 0057, 42e 0058. R58 is 42d's.

**Where this meets the others.** 41: what `prompt=create` does with `organization` is 41's; `sign_up` gives the app already; its pages and the invitation's should say "<the app's organization> sees who here uses <app>". 43: the head of the console for a customer. 40-3: its route for ending, which 42f only calls.

### 7. Left out of the first version

The app's look on a customer's pages. Ending a member or taking back an invitation by the app's key, which choice 5 does not give. A log in the app's organization of what its key did at customers. A person there reading a customer's people. A plan file's word for the switch. Asking for an organization in SAML and at the front check.

## Result: 42b (2026-12-28)

**An app can name the organization** (`organization`, the id of the claim), also with `prompt=none`. Without it the person is asked as before, with what they last came through first (`last_chosen`, migration 0056, theirs alone).

- One that is not theirs, is none, does not have the app or that they left answer alike, loud and quiet. For the quiet one the same is also written for each, so it takes as long. That costs one thing: with `prompt=none`, the log of an organization that somebody left does not show an app asking for it with them. By the page it does, as before.
- The app's word goes before `through` in the address of a page of ours, which a person can write.
- Recorded at every code that is issued, not only after a choice, so it is the one that they last used there.

**After the first review.** Where the app names the organization, that is the one that is asked and judged.

- Asking for access goes to that one alone, and only that the app opens through it is a yes: on the page that turned them away, on the page of their apps and in the letter.
- **Each organization that is asked by name has its own row** (`asked_access.named`, in 0056), with its own answer, its own seven days after a no and its own 30 days. Asked without a name is one row more, which counts for each organization of theirs that it was passed on to (`asked_of`) and has its no once all of those have said no, as before. So "You asked" and a no stand on the page of the organization that they are about. Who asked one by name before belonging to it, or comes back to it, can ask it then. What admins see and are written is as before. The address of that page says `only=1`, which a person can write and which changes what they alone are shown and whom they ask.
- A test sign-in (`/oauth/try`) with `organization` says what would come of that request: whether it would get in, and what the app would be told of them in that one. Of one that is not theirs it tells nothing.

**Not done, and weak.**

- The page of their apps has one line for each asking, and two for one app do not say which organization each was for: it has no organization's name.
- The ten that someone can wait for are ten answers, so asking two organizations for one app is two of them.
- SAML's page that asks does not put the last one first.
- A row of `last_chosen` stays when its app or organization is gone. It puts nothing first.

## Result: 42c (2026-12-28)

**The organization of an app makes its customers and finds them again** (`GET` and `POST /apps/{app}/customers`, `?their_id=`, `PATCH /apps/{app}/customers/{customer}`; `hallkeep app customers list|add|change`; migration 0057).

- A customer is made with the same function as by signing up. With `their_id`, which stands for one customer of the app. With a key, `Idempotency-Key` makes one however often it is sent, and what an agent asks for waits for a person, whose yes makes the id that was shown.
- **The owner's invitation carries the app,** and its page says who sees that they use it. Accepted or taken by signing up, the app is given once, with the invitation's role. It is given only while the app is still open there (refusal R62), and sent again the invitation still carries it.
- **It counts for whoever it is to,** also one who is or was at the app's own organization: an invitation is an admin's word, as their yes to a request for access is.
- With no mail server the link is handed to a person and never to a key (`no_mail_server`).
- **The app's id for a customer is what finds its data there** (refusal R63). The first one is written at once, as an app's server does after each sign-up. To change or take off one that is there, whoever does it says which it is (`in_place_of`, `--in-place-of`), so that of two at once the second takes nothing of the first, and an agent waits for a person. The page for a yes, the list of what waits and the log say the ids. An id that another customer had is no first one (`app_their_ids`, which keeps each id and whose it was, and nothing more of them): an agent waits and a person is refused once, and both read whose it was: by the name that its yes told this organization and not one it took since (ADR 0002), or that it is gone for good. The person then says it (`had_by`, which the command has no flag for: its key is always an agent's). The same customer gets its own again without either.
- **A customer can call itself like any other organization,** so its invitations, by letter and on the page, say whose customer it is. The organization keeps which app and whose it was made for, also once the app is closed to it, and both empty when either is removed. The walls let what the two are called be read, and nothing else of them.
- No customer is made for an app that is turned off (`customer_app_off`).

**Not done, and weak.**

- The list of invitations does not say which app one brings.
- Only the owner's invitation carries an app. Nobody can yet write one with an app by hand or by a key: 42d.
- Each id stays written down as long as the app does.
- The pages of signing up (41) say which organization an invitation is to, and not whose customer it is; they are pages of the app itself.
- A configuration file cannot make customers (left out with its reason in `crates/config/src/shape.rs`).

## Result: 42d (2026-12-28)

An app's server, with a key that names the app, reads a customer and its people, invites somebody, gives the app and takes it, over the five routes of the table above. What the organization took away stays away from the key (migration 0065), and each letter that the key causes is a line in the log of the app's organization, counted with the customers made in a day.

What differs from the paper, or it did not say:

- The last part of two of the paths is `{person}` and not `{membership}`, as in every other path of the API.
- `PUT` gives the role named and takes the other roles that were given by name. Without a role it leaves a grant with none.
- `DELETE` refuses as long as the app also comes through a group, so that its 204 always means that the person has it no more.
- A second invitation while one that brings the app waits is answered with that one, and no letter goes out. One that waits and does not bring the app is `their_admin_decides`, as is whatever else the customer has of the address.
- An invitation by the key for somebody who belongs there already adds the role to what they have.
- Losing the app is remembered, and so is an admin's no to somebody who asked for it, until a person there gives them the app. While somebody's asking is open there, the key does not give them the app either. A role that an admin took while the app stayed can be given again by the key.
- An invitation that the key sent brings back nobody who was ended or left there, whatever address it went to, since somebody can have several or had theirs changed. The key is answered as for anybody. An admin of the customer who sends it again makes it their own.
- The maker of the key being lowered while a change of the key waits is not looked at again; the key, its agent, the app and the opening are.
- Whoever signed up at the customer and waits for a yes there, or was told no, the key does not let in: `their_admin_decides`, and what they asked for stays open.
- The invitation that 42c promises is not made everywhere: at the one customer that the app's sign-up leads into, while new people wait for a yes, the app's server invites nobody new, and an admin there does. An admin's invitation goes past the wait, as before.
- The key's invitation does go past "only these domains", since that is the app's maker's own setting.
- An invitation that the key sent before the waiting was turned on still lets in, and whoever turns it on is not told how many are out. After a no, or after the app was taken, such an invitation gives nothing: whoever was told so belongs there, and who belongs uses no invitation.
- What the key is given of addresses is not written to `told_addresses`, because it counts already: the key reaches only customers that were made for its app, and is given only a verified address that the member said there is theirs, which is what `has_it!` in `settling.rs` counts. It counts while they show that address there, and no longer once they change it or lose the app.

## Result: 42e (2026-12-29)

- **The switch** is `apps.makes_customers`, off (migration 0058). `GET`, `POST` and `DELETE /apps/{app}/customer-making`, and `hallkeep app customers on|off`. A person turns it on who signed in just now; an agent waits for such a person. Anyone who manages the app turns it off.
- **It is judged where every change is weighed** (`Tx::the_apps_switch`): for a key that is good for named apps and names this one, the switch says whether making a customer goes on or waits, whatever the organization says. No id that another customer had goes on. The app's row is held meanwhile, so a switch that is turned off then is seen.
- **Five letters a day to one address** about one app's customers, whether to the owner of a new one or to whom the app's key invites (`customer_letters`, kept a day). What is counted is the mailbox (`hallkeep_sign_up::mailbox`): what follows a `+` does not count, nor do dots at Google. The address is not kept, only a mark of it and of the app that is made with the key ring (`KeyRing::mark`). Each app is counted by itself, so a key learns nothing of another app's letters, and over several apps of one organization the letters to one address add up, up to the organization's letters of a day. With another ring key, the day's count begins again. The organization that people sign up into is not counted.

**Not done, and weak.**

- The console has no switch on the app's page: that is 42f's. Until then it is `hallkeep app customers on|off`, and the API.
- With an address at its five, a key can still tell whether it belongs at one of this app's customers already, since nothing is written to whoever does and everybody else is refused. It learns nothing of another app's customers or of anyone elsewhere.

## Result: 42f (2026-12-29)

**What works now.**

- An app's page has the switch for making customers, among its settings, for OpenID and SAML apps. Turning it on asks for a fresh sign-in, as the API does.
- Where it is on, the yes to a new admin key that names the app says that its server then makes customers without asking anybody, and so do the console's words where such a key is made and on the agent's page.
- The admin of a customer has three places, People, Sign-in (how people sign in and how long it lasts) and Organization (the name, the log, ending it after the log was downloaded), with "in <app>" under the organization's name, on a phone too, and in the tab's title. The app stands beside each customer in the list of their organizations.
- People says of each whether they can open the app and as what, and invites with one field. Where a person is open, a button takes the app from them or lets them open it, and says what that does; where a group gives it, the page says so. A line of the log for what the app's key did says so in the console, as the API's sentence does.
- `/console/{organization id}`, with or without `/people`, is the way in. An address that is not theirs, or is none, has a page that says so.

**Decided while building.**

- `POST /invitations` has `app` (`hallkeep person invite --app`, and the agent's tool), for the app that the organization is a customer of and has open, and no other: of another the invitation's page would not say who sees them there. Without it an invitation gives no app, as before. It takes `manage_access` too, and an agent's waits where giving the app would. The answer, the log, the page of a yes and the invitation's page name the app. The console's form for a customer sends it and says so, with a tick that leaves it out.
- `GET /me` has `customer_of` (the app, its title and whose it is) for an organization that was made for an app and has it open still. After it closed the app it is an ordinary organization again, in the console too.
- A short name that is changed leaves the pages where they are.
- The app's key is told of no invitation that an admin or an agent of the customer made, and invites no address again whose invitation was ended there, before somebody there has invited it again or the ended one is cleared away (R58). One that ran out by itself does not stop it.
- Ending says what it does not reach: whoever is in an app that hears no sign-outs, what the app keeps itself, and the people's own ways to sign in.

**Weak or left.**

- A customer's admin has no Home, so what waits for a yes in the customer is listed nowhere in its console, and no letter goes out for it. The server's page `/approvals` (from My apps) lists it, and so does the link that the asking agent was given; nothing says that something waits.
- The app's look on these pages is not here (after 43).
- Ending uses 40-3's route. The app is told to sign people out, as whenever a sign-in ends; nothing tells its server that the organization ended.

