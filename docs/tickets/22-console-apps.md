# 22. Console: apps, and trying a sign-in

**Outcome:** someone who has never set up single sign-on connects an app in under five minutes, and knows that it works before telling anyone.

**Read:** `docs/design.md`, the app screens of design C, `console/README.md`, results of 14, 15b, 18 and 21; `docs/research/console-and-pages.md` sections 3 and 4.

**Owns:** `console/src/apps`.

## Build

- **Add an app, three things:** which app (a name, or later a template from 35), its address, who may use it. Then one page with the values to copy, each in the words the app's own settings page uses, and the secret once, saying so.
- **One page for an app:** who can use it and why; its connection; try it; what happened lately. Advanced is closed, says how many settings are in it and which are not the usual.
- **Nobody has access** is said plainly at the top of a new app, with the way to choose people.
- **Try it** (18): the steps as they happen, the claims the app would get, and "as this person" to see what they would meet.
- **Explain a sign-in:** from an entry or a reference number: where it stopped, why, the two addresses lined up, and the fix as a button when it is a safe one. Adding an address is offered only when its host is one the app already has.
- New secret, turning off, removing: each says first who loses what.
- "Copy as" command and file on each page.

- **Two ways to connect, one question.** An app either knows single sign-on, or it does not and stands behind a proxy (15, 15b). The form asks that in words that somebody knows who has never heard of OpenID, for instance "Does the app have a page for single sign-on, SSO or OpenID in its settings?", and "I do not know" is an answer too, with how to find out. A front check asks for the app's address and shows the file for the proxy they have, ready to copy, from `docs/front-check`.
- **A front check's address** (`oidc.front_check_address`, the note `no_redirect_address`) stands beside the redirect addresses, is never offered for that list, and says what it is.
- **The app as it is known to work** (18): the API says whether anybody got in since it was last changed. The app's page says so at its top, before everything else: works, has never been opened, or stopped working and since when.
- **An agent's change that waits** (17, on its way): a new app needs nobody. Leave room for one line, "The agent ops-agent asks to change this app's address", with the way to it; 24 makes the page behind it.
- What the page has no place for is named (`NotShown`), and the first load stays under 200 KB and the kit under 150: load what only this area needs with it.

- **What 12 left for this one.** An owner who joins lands in the console, where only "More", "My apps, and signing out" leads to showing that their address is theirs, and nothing says why to go: some apps, Grafana among them, let nobody in without one. The home of the console says it once, with the button, until it is done. The person's own log (recovery codes removed, passkeys) is shown nowhere yet: `/ways-in` or the console gets a page for it.

## Done when

Browser tests: add Grafana, copy, try, give access, sign in to the real one from 07. A wrong address and a missing grant are each found and fixed from their reference number. Every setting of an app in the API is on the page or named as one it does not show.

## Result

**Built**

- *Adding:* three questions (what it is called, its address, who can use it) and whether it has a setting for single sign-on, with yes chosen and "I am not sure" saying how to find out. The button and "Cancel". The short name is made of what it is called.
- *One page for an app, which shows what this moment needs.* New: paste, try, let people in, numbered, with one thing at a time in the accent. Stuck: what stopped it and what mends it at the top. Working: "It works" and who came last, then who can use it, then one line for the connection with the values, a new secret and the try in it. When the reader's own try changes it, the page goes to the top.
- *Nobody need know what a redirect address is.* The typed address is registered. When the app comes back to a page of its own, the page asks one question, "Grafana wants people sent back to /login/generic_oauth", and "Allow it" adds that address. The typed one stays: an address too many on the app's own host costs little, and Advanced takes it out.
- *Anybody can send a request in the name of an app, so the question is rare.* It is asked only for a sign-in that the page watched after its own button was pressed, of an app that nobody ever got into (`ever_worked`), that has no front check and is open to no other organization. Everything else is told the careful way, outside the accent: "Somebody asked in Metrics's name", both addresses, "Only if that address belongs to Metrics", and that it can be left as it is. On an app that nobody got into, what went wrong does not lead the page: it is one closed line under "Try it". A sign-in that got through is not undone by a link stopped right after it. A press only ever adds.
- *Try it* opens the app in a new tab and watches the reader's own sign-in. The test sign-in of 18 is linked for what the app is told, and anybody else can be checked without anything coming of it.
- *Explain:* from the page, from "Why?" beside an entry, and from a reference number. It says "you" to whoever it is about. A button only for what gives back what was meant to work: an address of the app, access, turning it on. Where an address was not written down whole, the page says why there is no button and opens the field for it.
- *A front check:* the file of `docs/front-check` for Caddy, nginx, Traefik or Envoy with the app's host in it, and the proxy's key once.
- A new secret, a new proxy key, turning off and removing each say first who loses what, other organizations' people included. A secret is called saved only when somebody pressed "I have saved it" in this browser: one that was made and not saved, also when the answer was lost, is called lost, and another is offered. Turning off and removing are at the end of Advanced. A row of the list says something only when the app does not work, nobody can use it, or it is off.
- *Copy as:* the commands and the part of a configuration file, with the app's roles, who was given which, and all of its front check. The file planned again changes nothing.
- A wrong secret has the button for a new one where it is said. An app that cannot keep a secret is said to be possible, with the command, under "It asks for more addresses".
- Every setting of an app and of its front check is under Advanced. Roles inside an app and offers to other organizations are not set here: the page says that they are there and which command changes them.

**What a person reads and presses** from "Add an app" to "It works", with an app that comes back to `/login/generic_oauth`: nine presses in the console, before and after, and two fields typed. Words on the panel at each step, before the second round of changes and after it:

| | The form | Added | Stopped | Allowed | Works | In all |
|---|---|---|---|---|---|---|
| Before | 60 | 166 | 225 | 176 | 202 | 829 |
| After | 55 | 161 | 105 | 112 | 108 | 541 |

The counts of after were taken before the last changes, which add the allowed address and two longer labels.

**Measured** in the real program: the first load is 134 KB gzip of the 200 allowed, and 53 KB of typefaces; the kit with React 143 KB of 150.

**Tested.** `bun run check` and the browser tests against the real program: the walk, at both widths, light and dark; a wrong address and a missing grant each mended from the number that was shown; an address at another host is never a button; a path that is not written down whole, typed in; a stranger's request before and during the watch, an app that worked before and a front check, each told the careful way; a code that nobody came for and a wrong secret that never worked, neither said to work or to have stopped; a secret that was not saved, and one whose answer was lost; what is copied, planned again with `hallkeep plan`; the front check; every setting made through the API shown and kept; whoever may only look. A real Grafana is added in the console, tried and opened (`console-apps-grafana.spec.ts`, which `scripts/test-containers` runs).

**The API does not say yet, so the page works it out or leaves it out**

- *Whether Hallkeep sends mail.* Without it `/ways-in` says that no code can be sent, and the console cannot say so before the button is pressed.
- *A person's own log:* it is in no route.
- *What an app would be told,* other than as the page of the test sign-in.
- *An agent's change that waits:* there is no route for it yet, so nothing is shown. Its line belongs at the top of the app's page.

**Decided here**

- Nothing is taken from an app's addresses by allowing one.
- The line of the connection says when the app was added, which is the day that is known.
- An app that cannot keep a secret is added with the command (`--public`): the new form asks nothing of it, and it cannot be changed later.
- Apps of other organizations that are open to this one are not in the list.
- A try is told only against what there was at the press. That is asked again while the new tab waits, and when it does not come in 2.5 seconds nothing is watched and the page says so. Before, one read that broke off made the page take the try itself for what was there before, and say nothing of it.
- After five minutes the page no longer says that it waits, since it looks no more.

**Touched outside.** `audit/Reference.tsx`: a button from a number to why it stopped. `log/Sentence.tsx`: "gave yourself access". `save/SavingForm.tsx`: "Cancel" for a new thing. `app/Lines.tsx`: what a screen reader hears for a line's button. `Dockerfile` and `.dockerignore`: the console's build reads `docs/front-check`. `tests/browser`: `app.ts` can be set up from pasted values; `held()` taken out of `pictures()`; `console.spec.ts` opens Advanced, where the fields that it saves now are; `playwright.config.ts` and `scripts/test-containers` run the Grafana test; `app.ts` can ignore who is sent back to it.

**The console's home, for an address that is not shown to be theirs** (what ticket 12 left to this one): it says that no app is told it yet, with a button to `/ways-in`, until it is (`home/Home.tsx`, `console-home.spec.ts`). `api/organization.ts` says whether it is, and the sample of the parts page with it.

**Home, beside something open** (found while 23 was built): what happened was dropped as soon as anything was opened. Wide, it is now the list on the left, as in every other area (`home/Home.tsx`, `console-home.spec.ts`). In every area, what is opened now stays in view beside its list and scrolls by itself, so the 40th row opens where the reader is (`frame/Beside.css`, and one line of `Beside.tsx` that starts each thing at its top). On a phone as before.

**Left, and weak**

- Chromium only, and no screen reader was tried.
- The try is watched for five minutes, by asking every two seconds.
- Grafana takes nobody without an email address, and the console cannot yet say that this is why.

