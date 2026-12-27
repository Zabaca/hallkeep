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
