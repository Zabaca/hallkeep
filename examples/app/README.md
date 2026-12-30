# Notes, an app with customers

A small tool that several organizations use, each with notes of its own. It signs people in with [`@hallkeep/js`](../../packages/js/README.md) and shows what an app has to do so that no customer ever sees another's. You need Docker, Rust and bun, and Chrome or Firefox on the same machine: Safari keeps no sign-in without `https`.

```sh
examples/app/try       # starts Hallkeep and Notes, and prints a link for each person
scripts/demo end       # ends all of it, once Ctrl-C has ended Notes
```

The first start builds Hallkeep, which takes minutes. Northwind Dental makes Notes. Lakeside Bakery and Harbor Books use it, and Ana Duarte works at both: at the bakery she writes, and at the bookshop she reads.

## To try

1. Open Ana's two links in one browser. Sign in to Notes, and Hallkeep asks where. Write a note at the bakery.
2. Open Notes in a second tab and change to Harbor Books there. The note is not there, and neither is the form.
3. Go back to the first tab and send its form. Nothing is written at either: Notes says that you are somewhere else now.
4. In the first tab, go to the other organization, so that Ana is at the bakery again. Open June's link in another browser, or a private window, choose "Remove it" and make a passkey: the one that June had was a script's, and nobody has it any more. In the console, find Ana and press Take out beside Editors. Ana presses Remove, and is told that she reads.
5. June writes notes. She invites a colleague by an address, such as `mina@example.com`. The link of the letter is printed in the terminal: open it in a third browser and make a passkey. Mina reads the notes, and cannot write or invite.
6. Press "who belongs to it, and who writes" as June: these are the bakery's own pages in Hallkeep, where she puts Mina into the group Editors, or ends her place there. If she ends it, Notes cannot invite Mina again.
7. Sign out in Hallkeep, and Notes knows nobody.
8. Open Notes in one more browser and press "Sign up", with an address such as `sam@example.com`. The six digits of the letter are printed in the terminal. Say what your organization is called, and you are in Notes, which has nothing of the others. You own that organization and only read so far. Go to its pages at Hallkeep from there, open Notes under Apps, "From other organizations", let yourself in as Editor, and open Notes again.

**The letters.** [`mail.ts`](mail.ts) is a mail server for this demo only: it listens on this machine alone, takes every letter and sends none. The link or the digits in a letter are a secret of the person it is for, because whoever has them comes in as that person. So they are printed in the terminal and nowhere else, and an app that runs for real never sees them.

## What to take from it

| Rule | Where |
|---|---|
| **Every address names the organization,** and the session is asked for at that one. A tab that was left at another customer gets an error and never the wrong customer | `at` in [`app.ts`](app.ts) |
| **Everything is kept by the organization.** `sub` is the same at every customer, so it says who wrote a note and never whose note it is | [`notes.ts`](notes.ts) |
| **The role is looked at where something is done,** also when the button is not drawn | `at` |
| **What cannot be undone asks Hallkeep at once.** Otherwise a role that was taken away counts for up to five minutes more | removing a note and inviting, in `at` |
| **Notes invites with a key of its own, and gives no role.** The key is made for Notes alone and stays on the server, since it can invite at every customer. An editor lets somebody read and no more; who writes is for the customer's admins | [`invite.ts`](invite.ts) |
| **What an admin of the customer took away stays away.** Hallkeep refuses to invite that person again, and Notes says to ask an admin | `invite.ts` |
| **The customer's own pages are a link,** `<issuer>/console/<the organization's id>/people`. Hallkeep asks who comes there, so Notes shows it to everybody | `at` |
| **Signing up is a link and nothing more.** It names no organization, Hallkeep makes one, and whoever comes back is signed in at it. Notes learns of the customer with their first request | `signUpPath` in [`app.ts`](app.ts) |
| **Whoever signs up owns their organization, and can take every role of the app there.** So `editor` says something about one customer's notes, and no role opens what is Northwind Dental's own or another customer's | the roles in [`fill.ts`](fill.ts) |
| **An API goes by the access token alone.** An organization in the address is only held against it. `check` asks nobody; `who` asks Hallkeep for the roles | `api` in `app.ts` |
| **A page that is seen again asks who is there.** `no-store` alone does not keep the button Back from showing it after signing out in Hallkeep | [`back.js`](back.js), [`pages.ts`](pages.ts) |
| **What an organization calls itself is shown as text,** and nobody is known by it | [`pages.ts`](pages.ts) |

One page is made with React, [`search.tsx`](search.tsx): it is covered when you come back to it after going over in another tab. All the others are made on the server.

Notes keeps its notes and sign-ins in memory, so a restart empties it. An app that runs for real keeps both in a database, and the library's README says what a store has to do.

[`fill.ts`](fill.ts) makes the customers and invites the people, through the pages and the API of Hallkeep. Each customer is made for Notes, as `hallkeep app customers add` does it, and its owner comes in by a letter. That is what lets Notes invite people there: at an organization that took the app by an offer it cannot. An owner sees such an app in their console under Apps, "From other organizations", and gives access to it there, with `hallkeep access` or by the API. Here two groups have it.

It also turns signing up on, as this does, and gives Notes an address for its terms (`hallkeep look set --app notes --terms-address`), which stands on the page where somebody signs up. What they agreed to, and when, is kept by Hallkeep. The address has to begin with `https://`, which Notes does not on your machine, so the demo has one that is made up.

```sh
hallkeep app sign-up notes --own --keeps-apart
```

`--keeps-apart` is the word of whoever makes the app that it keeps its customers apart, which the first two rules above are. [What it means, and what follows from it](../../docs/apps/README.md#customers-who-sign-up-by-themselves).
