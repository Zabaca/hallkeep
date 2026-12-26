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
- *Nobody need know what a redirect address is.* The typed address is registered. When the app comes back to a page of its own, the page asks one question, "Grafana wants people sent back to /login/generic_oauth", and "Allow it" puts that address in the place of the typed one.
- *Try it* opens the app in a new tab and watches the reader's own sign-in. The test sign-in of 18 is linked for what the app is told, and anybody else can be checked without anything coming of it.
- *Explain:* from the page, from "Why?" beside an entry, and from a reference number. It says "you" to whoever it is about. A button only for what gives back what was meant to work: an address of the app, access, turning it on. Where an address was not written down whole, the page says why there is no button and opens the field for it.
- *A front check:* the file of `docs/front-check` for Caddy, nginx, Traefik or Envoy with the app's host in it, and the proxy's key once.
- A new secret, a new proxy key, turning off and removing each say first who loses what. Turning off and removing are at the end of Advanced. A row of the list says something only when the app does not work, nobody can use it, or it is off.
- Every setting of an app and of its front check is under Advanced. Roles inside an app and offers to other organizations are not set here: the page says that they are there and which command changes them.

**What a person reads and presses** from "Add an app" to "It works", with an app that comes back to `/login/generic_oauth`: nine presses in the console, before and after, and two fields typed. Words on the panel at each step, before the second round of changes and after it:

| | The form | Added | Stopped | Allowed | Works | In all |
|---|---|---|---|---|---|---|
| Before | 60 | 166 | 225 | 176 | 202 | 829 |
| After | 55 | 161 | 105 | 112 | 108 | 541 |

The counts of after were taken before the lead's points 8 to 10, which add the allowed address and two longer labels.

**Measured** in the real program: the first load is 134 KB gzip of the 200 allowed, and 53 KB of typefaces; the kit with React 143 KB of 150.

**Tested.** `bun run check` and the browser tests against the real program: the walk, at both widths, light and dark; a wrong address and a missing grant each mended from the number that was shown; an address at another host is never a button; a path that is not written down whole, typed in; the front check; every setting made through the API shown and kept; whoever may only look. A real Grafana is added in the console, tried and opened (`console-apps-grafana.spec.ts`, which `scripts/test-containers` runs).

**The API does not say yet, so the page works it out or leaves it out**

- *Whether an app works.* The pages read `sign_ins` of the app, in the shape of the branch `for-the-console`. While it is not there, `standing.ts` makes it of the app's entries in the log, the newest 50, and the list cannot say "Does not work". Whether anybody ever got in, which decides between a question and a failure, is read from the log in both cases: the field does not say it.
- *Whether the owner's address is verified.* So the home of the console does not yet say what 12 left for this ticket. A person's own log is in no route.
- *What an app would be told,* other than as the page of the test sign-in.
- *An agent's change that waits:* there is no route for it yet, so nothing is shown. Its line belongs at the top of the app's page.

**Decided here**

- The typed address is replaced only for an app that nobody got into, whose one redirect address is its launch address.
- An app that cannot keep a secret is added with the command (`--public`): the new form asks nothing of it, and it cannot be changed later.
- Apps of other organizations that are open to this one are not in the list.

**Touched outside.** `audit/Reference.tsx`: a button from a number to why it stopped. `log/Sentence.tsx`: "gave yourself access". `save/SavingForm.tsx`: "Cancel" for a new thing. `app/Lines.tsx`: what a screen reader hears for a line's button. `Dockerfile` and `.dockerignore`: the console's build reads `docs/front-check`. `tests/browser`: `app.ts` can be set up from pasted values; `held()` taken out of `pictures()`; `console.spec.ts` opens Advanced, where the fields that it saves now are; `playwright.config.ts` and `scripts/test-containers` run the Grafana test.

**Left, and weak**

- Chromium only, and no screen reader was tried.
- The try is watched for five minutes, by asking every two seconds.
- Grafana takes nobody without an email address, and the console cannot yet say that this is why.

