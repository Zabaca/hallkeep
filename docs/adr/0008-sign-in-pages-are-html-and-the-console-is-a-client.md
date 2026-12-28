# 8. Sign-in pages are HTML from the server, and the console is a separate React client

Status: accepted, 2026-12-23

## Context

The sign-in pages see passwords and codes, load on every device a person owns, and have to work in the OpenID conformance suite's browser, which cannot run a React page. The console is an application with many screens and state, used by few.

## Decision

- **Sign-in pages** are rendered by the server as HTML forms. They carry only the script a passkey needs, as one small file of our own, under a content security policy that allows nothing else and no framing.
- **A form leads on to an app by a page of ours.** `form-action 'self'` holds for every address that a form's answer redirects to, and Chromium stops at the app's without a word (tried on 2026-12-27; Firefox and WebKit went on). The policy stays as strict as it is: to name the app's address in it would not do, since an app can send people on again. So the answer is a page that goes on by itself without a script (`meta refresh`), with a link for whoever stays on it. It holds our own address and no code, and browsers keep it out of what one goes back to. Every address that takes a form says in `crates/hallkeep/tests/forms.rs` where it leads.
- **One page has a policy of its own: the one that brings an answer by SAML to an app.** That answer goes as a form to the app's address, and many apps lead on from there to another host. With the app's own address or host in `form-action`, Chromium 161.0.8219.4 stops where the app does so, without a word; Firefox 162.0.1 and WebKit 27.2 go on (tried on 2026-12-27 with the walk in `tests/browser/journeys/onward.spec.ts`; in a try before that, WebKit stopped too, and why the two differ was not looked for). So there `form-action` has the scheme alone: `https:`, and `http:` beside it for an app that was registered with it. In its place the page is held by what is on it: one form, to the one address of the app's that this answer is for, everything in it escaped, and no code but the small file that sends it. The rest of the policy is the same, framing too, and no other page differs. Without a script it has a button that says where it leads. Refusal R49 has the tests.
- **The console** is React and TypeScript, with its API client generated from the API description (ADR 0005). It is built to static files and included in the one program (ADR 0003).
- **Simple first, advanced on demand.** A form shows what most people need. Whatever else the API holds sits under "Advanced", and a form that does not show a value says it is set and never clears it.

## Consequences

- A sign-in works without script, except with a passkey.
- Building the program needs the console built first. A plain `cargo build` still works, with a page that says the console is not included.
- Two places draw screens, so they share one file of colours, type and spacing.

- What someone was on their way to is kept in the database and never in an address: the address holds only an id, `?request=<id>`, that is worth nothing without the browser's own cookie. With the id in a cookie instead, two apps opened in two tabs would get in each other's way.
- Every link is made from the stored issuer. `Host` and what a proxy adds are never read, so a proxy in front needs no special settings and a visitor cannot choose where a link leads.

## Alternatives considered

- **Everything from the server.** One toolchain, but a console with live previews, plans and search turns into script by hand.
- **Everything in React.** The failure the conformance suite shows is also the one an old phone shows.
