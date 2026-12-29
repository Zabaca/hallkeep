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
5. Sign out in Hallkeep, and Notes knows nobody.

## What to take from it

| Rule | Where |
|---|---|
| **Every address names the organization,** and the session is asked for at that one. A tab that was left at another customer gets an error and never the wrong customer | `at` in [`app.ts`](app.ts) |
| **Everything is kept by the organization.** `sub` is the same at every customer, so it says who wrote a note and never whose note it is | [`notes.ts`](notes.ts) |
| **The role is looked at where something is done,** also when the button is not drawn | `at` |
| **What cannot be undone asks Hallkeep at once.** Otherwise a role that was taken away counts for up to five minutes more | removing a note, in `at` |
| **An API goes by the access token alone.** An organization in the address is only held against it. `check` asks nobody; `who` asks Hallkeep for the roles | `api` in `app.ts` |
| **A page that is seen again asks who is there.** `no-store` alone does not keep the button Back from showing it after signing out in Hallkeep | [`back.js`](back.js), [`pages.ts`](pages.ts) |
| **What an organization calls itself is shown as text,** and nobody is known by it | [`pages.ts`](pages.ts) |

One page is made with React, [`search.tsx`](search.tsx): it is covered when you come back to it after going over in another tab. All the others are made on the server.

Notes keeps its notes and sign-ins in memory, so a restart empties it. An app that runs for real keeps both in a database, and the library's README says what a store has to do.

[`fill.ts`](fill.ts) makes the customers and invites the people, through the pages and the API of Hallkeep. Making an organization is done at the machine that Hallkeep runs on, with `hallkeep organization create`. The app is then offered to it, and its owner accepts. An owner sees such an app in their console under Apps, "From other organizations", and gives access to it there, with `hallkeep access` or by the API. Here two groups have it.
