# 22. Console: apps, and trying a sign-in

**Outcome:** someone who has never set up single sign-on connects an app in under five minutes, and knows that it works before telling anyone.

**Read:** `docs/design.md`, the app screens of design C, results of 14, 18 and 21; `docs/research/console-and-pages.md` sections 3 and 4.

**Owns:** `console/src/apps`.

## Build

- **Add an app, three things:** which app (a name, or later a template from 35), its address, who may use it. Then one page with the values to copy, each in the words the app's own settings page uses, and the secret once, saying so.
- **One page for an app:** who can use it and why; its connection; try it; what happened lately. Advanced is closed, says how many settings are in it and which are not the usual.
- **Nobody has access** is said plainly at the top of a new app, with the way to choose people.
- **Try it** (18): the steps as they happen, the claims the app would get, and "as this person" to see what they would meet.
- **Explain a sign-in:** from an entry or a reference number: where it stopped, why, the two addresses lined up, and the fix as a button when it is a safe one. Adding an address is offered only when its host is one the app already has.
- New secret, turning off, removing: each says first who loses what.
- "Copy as" command and file on each page.

- **What 12 left for this one.** An owner who joins lands in the console, where only "More", "My apps, and signing out" leads to showing that their address is theirs, and nothing says why to go: some apps, Grafana among them, let nobody in without one. The home of the console says it once, with the button, until it is done. The person's own log (recovery codes removed, passkeys) is shown nowhere yet: `/ways-in` or the console gets a page for it.

## Done when

Browser tests: add Grafana, copy, try, give access, sign in to the real one from 07. A wrong address and a missing grant are each found and fixed from their reference number. Every setting of an app in the API is on the page or named as one it does not show.
