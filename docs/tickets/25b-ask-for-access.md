# 25b. Asking for access

**Outcome:** whoever meets "you have no access to this app" asks for it with one press, and an admin gives it with one, without either writing to the other.

**Read:** `docs/refusals.md`, results of 13, 14, 18 and 22; ADR 0002, 0005.

**Owns:** the table and walls of requests (migration 0029), their part of `core`, `store`, `api`, the command, the letter, and on the console's Home what waits.

## Build

- **To ask:** somebody signed in, a member of the organization, for an app that they may know of. Once for each app until it is answered; asking again changes nothing. A few words why are optional and are shown as plain text.
- **What they may know of** is the hard part. Today the page of no access says the same for an app that exists and is not theirs as for whatever else that page is for: read it first, and nothing new may be told by asking, by the answer or by the time it takes. An app that another organization opened to theirs counts as well.
- **To answer:** whoever may give access to that app, in the console, by the API and the command. Yes means a grant to that person, or the group that the admin picks, with the usual checks (R19, and approval when an agent answers, once 17 is in). No takes an optional reason. The person sees the answer on their page.
- **Home** shows admins how many wait, and answering takes one press for the usual case.
- **A letter** to admins when the first one waits, not one for each; nothing without a mail server.
- **It ends by itself** when the person gets in another way, leaves, or the app goes, and after 30 days.
- Limits: what one person can have waiting, and how often one can ask after a no. The log has the asking and the answer.
- Everything that grows with everybody is looked up by an index, by old counts too (`count_as`).

## Done when

Each rule above has a test that fails without it; every route is run as organization B on A's ids; the walls hold for person, organization and agent; a browser test asks and answers.

## Result

**Built**

- *To ask* is one button on the page that turned somebody away, and "ask again" on the page of their apps. There is no route of the API for it and no list of apps: they ask where they stand. Few words why are optional, one line of at most 300 characters.
- *To answer:* `GET /access-requests`, `GET /access-requests/{request}`, and `POST` to its `accept` and `decline`; `hallkeep access-request list`, `accept` and `decline`; and the console's Home, whose title says how many wait. There "Give access" is one press, for that person alone. A group is picked by the API and the command (`group`), or by giving that group access or putting them in it, which answers as well.
- *A letter* to at most 20 admins when the first one waits, only to an address that was shown to be theirs, without the words of whoever asks.
- *It ends* in the same change that lets them in, by whichever way, that ends their membership or removes or closes the app; and after 30 days.
- *Limits:* ten that wait for one person in all organizations, one for each app; again 7 days after a no; tries for each session and address as for the page itself (10b).

**What asking tells** (refusal R33)

- There are two tables. `asked_access` is the person's: what they asked for, what it was called then, and a no. `access_requests` is the organization's, and there only when an admin there could say yes. The press writes the first and queues a job, the same for all four reasons to be turned away. The job looks where it can be answered and tells nobody: no page waits for it or changes by it.
- So "You asked for this" also stands there for somebody whose organization does not use the app, and they hear nothing for 30 days. The page says "If an admin can open it to you, they see that you ask". That is the price of not telling them which it is.
- Their line goes when the app opens for them, and not when access was given: until then it reads as if it still waited.
- With several organizations that could say yes, a no is shown once all of them have said it, and each sees only its own.
- `asked_access` has no foreign key to the app. With one, removing an app would show, and would wait for whoever is on their way into it. A test of tickets before this one found that.

**For those who come after**

- 17: an answer is one function, `Store::answer_access_request`, through `Store::change` like any other change, so an agent's yes is judged there. It does not wait for a person, because an agent gives access without one too. Whoever would say yes to an agent about their own request is refused like whoever answers it themselves.
- 34: a trigger on the end of a membership ends their requests, whichever change ends it, so its `end_membership` needs no line for this.
- 44: a session that came only through an outside login is offered nothing and shown nothing of this. Whoever runs that login could otherwise ask and read in their name.
- A press decides again whether they are turned away, so the log has a second `app_refused` for it.
- Somebody who is disabled has no session, so no page to compare. For them only the store's side is compared with the other three.

**Tested**

- Each rule has a test; `docs/refusals.md` R33 names them. Two answers at once are run against each other. So is a request on its way to the admins against the person getting in or leaving, the app being removed and a second press: each ends in one state, and without the lock that sees to it the test fails.
- The four reasons are compared by page, status, headers and what is queued (the fourth as said above).
- Every route as organization B on A's ids and with each role; the walls for person, organization and agent.
- A browser asks and answers, yes and no, with the keyboard; Home with who waits at 360 and 1440 px, light and dark, by axe. It found that the worker knew of no mail server, so that no letter would have gone out through the installation's own: mended in `serve.rs`, and held by a test without a browser.
- With 5000 that wait, a tenth of them in the organization, nothing here reads those of others, whatever Postgres counted last. In the organization's own it can read all of them. Giving a group access while thousands wait does not compare each with each: a reviewer found that it took 3.3 s by old counts, and was refused beyond that.
- Left over from the lists by name: a name with marks, a plain address and one of another alphabet, each found by what is typed, with `total`.

**Not done**

- The time that the page takes is not measured for the four reasons. What they do is the same. When a code of one's own comes says nothing either, since codes go by the clock of ticket 12: 0.2 to 2.3 standard deviations in three runs, up to 0.9 between two apps for which nobody could say yes (16 of each), and 4.8 without that clock.
- Home shows the oldest 200 that wait and says "More than 200" beyond that, five at first.
- A yes on Home for a group: see above.
