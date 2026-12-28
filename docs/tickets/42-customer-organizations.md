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
- Ending an organization: what goes, what is kept for how long, an export first.
- **An app's own server makes customers by itself** only after a person has said so once for that app: the switch in 41, built by whichever of the two builds the route.
- **The page for a yes to a new customer** says that the customer is not made yet, and of which organization its owner can change everything: of the new one, and not of this one. The request keeps the id of the customer to be made, so that the yes makes what was shown.
- **Whoever was ended at a customer stays out by every way that asks no admin there:** an invitation by the app's key is refused for an address that somebody left with (`Tx::who_left`), since the key speaks for no admin of the customer, and a domain that was proven brings none of them back. A test for each.
- **An offer cannot dodge a no** (review of 14): an organization that offers an app can take the offer back and make it again, so that a refusal of the one that was seen answers `offer_not_found` and no day without offers begins. Once others than the operator can make organizations, a refusal of an offer that was taken back a short while ago counts too.

## Done when

The example app of 46 runs with two customers whose people overlap in one person, and the walking tests pass from each side and from the app's maker's. The app's key tries every route in a customer's organization and the table is what it finds.

## On paper (2026-12-28, nothing built yet)

By reading `40-customer` at d27a4dfb. **(Owner)** marks what is the owner's to choose; the proposal beside it is what gets built if nobody says otherwise. Where this differs from "Build" above, this is newer.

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

**What the key is told of a person:** the membership, the name, the id that the app gets for them at sign-in when there is one, and the address by the rule of `Tx::profile` (R43), never the written one. A person at the app's organization reads none of this: the door takes a key.

**An invitation by the key.** For somebody who belongs there already, it gives them the app and answers alike. For an address that somebody left with it is refused (`Tx::who_left`), since the key speaks for no admin there. A second address of the same person is not caught by this.

**The invitation has to carry the app.** As 40-2 has it, neither the first owner nor whoever the app invites can open the app after accepting. So an invitation gets the app, and a role in it, that accepting gives, if the app is still open there.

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
| A membership that is not there, has ended or is of another organization | as for one that is none | 404 |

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
- **On:** a key that names the app, with the role admin, makes a customer at once. Every other agent waits.
- **Off:** every agent waits, the app's own key too, whatever the organization says of its agents. That makes "no key makes a customer without a yes" true (a row of `docs/later.md`).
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
- Not an id at all: `invalid_request` to the app, naming the parameter. An id that is not theirs, is none, does not have the app or has ended: the usual refusal, the same for each.
- The claim stays `{id, name}`. A refresh stays in the organization that it began in.
- **Switching:** the app asks again with another `organization`. No sign-in unless that one's rules ask for one. With `prompt=none` the same.
- **Choosing without it:** as now, the person is asked. `last_chosen` (person, app, organization), which is the person's alone, puts that one first. It is never taken silently (ADR 0007).
- Not for SAML apps or the front check.

### 5. A proven domain: later

A record `_hallkeep.<domain>` in TXT with a value of the organization's own; looked at when an admin asks and once a day; missing three days in a row, it lets nobody new in, and whoever is in stays. Each organization proves with its own value, so two can prove one domain and neither is told. Where two customers of one app let a domain join, whoever has shown an address there is asked which. It needs a library that asks for TXT records.

**I would leave it out of 42's first version** and make it a part of its own after 41: all that it does, it does at a sign-up, which 41 is building.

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

**Migrations.** 0053 is mine, and four parts need a column or a table (42a, b, c, e). A migration on `main` does not change, so: three more numbers, or all of it in 0053 with the first part that goes.

**Where this meets the others.** 41: what `prompt=create` does with `organization` is 41's; `sign_up` gives the app already; its pages and the invitation's should say "<the app's organization> sees who here uses <app>". 43: the head of the console for a customer. 40-3: its route for ending, which 42f only calls.

### 7. Left out of the first version

Domains (section 5). The app's look on a customer's pages. Ending a member or taking back an invitation by the app's key, which choice 5 does not give. A log in the app's organization of what its key did at customers. A person there reading a customer's people. A plan file's word for the switch. Asking for an organization in SAML and at the front check.
