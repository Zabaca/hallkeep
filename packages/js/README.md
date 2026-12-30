# @hallkeep/js

Sign people in to a TypeScript app with Hallkeep, on Node 22 and later, Bun and Cloudflare Workers. It is for code that runs on a server. This is the reference. [An app of your own](../../docs/apps/README.md) says what to decide and in which order to go, and [the page for agents](../../docs/apps/agents.md) is for an agent that does it. It is not on npm yet: build it with `bun install && bun run build`, and depend on it by path (`"@hallkeep/js": "file:../hallkeep/packages/js"`). npm makes a link to that folder: build again and the app has it, but `node_modules` there has to stay, and an app with React finds a second React in it. `npm install --install-links` makes a copy in its place, and so does Bun.

## 1. Tell Hallkeep of the app

`hallkeep` is the program itself, and works with a server that runs. Give it the server's address and a key that may manage apps:

```sh
export HALLKEEP_SERVER=https://login.example.com HALLKEEP_KEY=...
hallkeep app add notes --title Notes \
  --redirect http://localhost:3000/auth/callback \
  --logout http://localhost:3000/ \
  --tell-sign-out http://localhost:3000/auth/backchannel \
  --offline-access
hallkeep app-role add notes editor --title Editor
hallkeep access grant --app notes --person robin@example.com --role editor
```

The first command prints the client id and secret. In production the addresses begin with `https://`. `--tell-sign-out` has Hallkeep tell the app at once when somebody is signed out; Hallkeep reaches a private address only when `HALLKEEP_OUTGOING_NETWORKS` names it.

## 2. Add it to the app

```ts
// app.ts
import { createHallkeep, HallkeepError, memoryStore } from "@hallkeep/js";

const hallkeep = createHallkeep({
  issuer: "http://localhost:8080", // Hallkeep's public address, letter for letter
  clientId: process.env.CLIENT_ID!,
  clientSecret: process.env.CLIENT_SECRET!,
  url: "http://localhost:3000", // this app
  secret: process.env.SECRET!, // openssl rand -base64 32
  store: memoryStore(), // one process only: see "The store"
  roles: ["editor"], // the app's own, as they are named in Hallkeep
});

const escaped = (text: string) => text.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

async function app(request: Request): Promise<Response> {
  try {
    const answer = await hallkeep.handle(request); // the routes under /auth
    if (answer) return answer;

    const session = await hallkeep.session(request); // who is this
    const html = session
      ? `<p>Hello ${escaped(session.person.name ?? "")}, at ${escaped(session.organization.title)}</p>
         ${session.hasRole("editor") ? "<p>You may write here.</p>" : ""}
         <form method="post" action="${hallkeep.signOutPath}"><button>Sign out</button></form>`
      : `<a href="${hallkeep.signInPath("/")}">Sign in</a>`;
    // Or the button Back shows it to whoever sits there after them: see "A page that is seen again".
    return new Response(html, { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });
  } catch (error) {
    if (error instanceof HallkeepError) return hallkeep.problem(error, request); // such as: Hallkeep did not answer
    throw error;
  }
}
```

On **Bun**:

```ts
Bun.serve({ port: 3000, fetch: app });
```

On **Node** (read a request's body nowhere before `handle`):

```ts
import { createServer } from "node:http";
import { send, toRequest } from "@hallkeep/js/node";

createServer(async (req, res) => {
  try {
    await send(await app(toRequest(req, "http://localhost:3000")), res);
  } catch (error) {
    console.error(error); // an error that nothing catches ends Node, for everyone
    if (!res.headersSent) res.writeHead(500);
    res.end();
  }
}).listen(3000);
```

On **Express** 4 and 5 (tried with 4.22 and 5.3), before anything that reads a body:

```ts
import express, { type ErrorRequestHandler, type RequestHandler } from "express";
import { HallkeepError } from "@hallkeep/js";
import { send, toRequest } from "@hallkeep/js/node";

/** Express 4 does not catch what an async function throws, and one such error ends Node, for everyone. */
const caught =
  (does: (...of: Parameters<RequestHandler>) => Promise<unknown>): RequestHandler =>
  (req, res, next) =>
    void does(req, res, next).catch(next);

const app = express();
app.use(
  caught(async (req, res, next) => {
    const request = toRequest(req, "http://localhost:3000"); // the app's own address
    res.locals.request = request;
    const answer = await hallkeep.handle(request);
    if (answer) return send(answer, res);
    res.set("cache-control", "no-store"); // for every page behind signing in
    next();
  }),
);

// your body parsers here, then each of your addresses in `caught`
app.get(
  "/o/:organization/notes",
  caught(async (req, res) => {
    const { organization } = req.params as { organization: string };
    const session = await hallkeep.session(res.locals.request, { organization });
    if (!session) return res.redirect(hallkeep.signInPath(req.originalUrl, { organization }));
    res.type("text").send(`Notes of ${session.organization.title}`);
  }),
);

// after all of them
const refused: ErrorRequestHandler = (error, req, res, next) => {
  if (!(error instanceof HallkeepError)) return next(error);
  send(req.path.startsWith("/api/") ? error.response() : hallkeep.problem(error, res.locals.request), res).catch(next);
};
app.use(refused);
```

A framework that has the web's own `Request` gives it to `handle` and `session` as it is.

On **Workers**, keep the sign-ins in Durable Objects, and make `hallkeep` once for each isolate:

```ts
import { createHallkeep, type Hallkeep } from "@hallkeep/js";
import { durableStore, HallkeepStore } from "@hallkeep/js/workers";

export { HallkeepStore };
let hallkeep: Hallkeep | undefined;

export default {
  fetch(request: Request, env: Env) {
    hallkeep ??= createHallkeep({ /* as above, with env.CLIENT_ID and so on */ store: durableStore(env.HALLKEEP) });
    // as `app` above
  },
};
```

```jsonc
// wrangler.jsonc
"durable_objects": { "bindings": [{ "name": "HALLKEEP", "class_name": "HallkeepStore" }] },
"migrations": [{ "tag": "v1", "new_sqlite_classes": ["HallkeepStore"] }]
```

The two secrets do not go into that file: `wrangler secret put CLIENT_SECRET`, and the same for `SECRET`. They are then in `env`.

**Safari, on your own machine:** it drops `Secure` cookies on `http://localhost`, so signing in fails there. Try your app in Chrome or Firefox, or serve it over `https` on your machine and give that address as `url` and to Hallkeep.

## 3. An app with customers

Each customer is an organization, and **a sign-in is somebody at one of them.** Whoever belongs to two has the same `sub` at both. Three rules keep their data apart:

1. **Keep everything by `session.organization.id`,** and look for each thing by that and its own id together: at `/o/<Lakeside>/notes/17`, note 17 can be of Harbor Books, and only your query sees it. Keep what is somebody's own by that and `session.person.sub` together. By `sub` or `email` alone, what Ana has at Lakeside Bakery shows at Harbor Books.
2. **Name the organization in the address of each page and form,** such as `/o/<id>/notes`, **and ask for the session there:**

   ```js
   const session = await hallkeep.session(request, { organization: idFromTheAddress });
   ```

   A browser has one sign-in. Somebody who goes over to Harbor Books in one tab still has a form of Lakeside Bakery open in another, and without this it would write into the wrong one. With it, that throws a `HallkeepError` with the code `organization` (409), and `hallkeep.problem` answers with a page that has the button to go over. The same goes for what the script of a page fetches: give the organization in those addresses too. One that is given and is undefined, as when a route has another name for it, is an error and not a sign-in at any.
3. **Look at the role each time:** `session.hasRole("editor")`. The app names its roles once, in `roles`, and any other is an error. Roles are those at this organization.

**Your own forms need a guard against sister hosts.** The cookie does not come with a form of another site, but it does with one of `other.example.com` when the app is at `app.example.com`. The library's routes turn that away, and yours do it with this, for whatever is not `GET` or `HEAD`:

```js
const site = request.headers.get("sec-fetch-site");
const isOurs = site ? site === "same-origin" : request.headers.get("origin") === "http://localhost:3000"; // the app's own address
if (!isOurs) return new Response(null, { status: 403 });
```

An older browser sends no `Sec-Fetch-Site`, and each sends `Origin` with a form. What has neither comes from no page of yours.

To go over, a form sends a `POST` to `hallkeep.switchPath`, with the field `organization` or without it to be asked, and with `return_to`. A link cannot do it. `signInPath("/", { organization })` leads somebody who is not signed in yet to that one.

`session.organization` has the `id`, which never changes, the short name `name`, and the `title`. **Show the title as text, and find nothing by it:** somebody there typed it, it can change, and two organizations can have the same.

At Hallkeep this is the parameter `organization` of the request to sign in, for an app that does without this library. It takes the `id` alone, and a request with anything else in it is refused as `invalid_request`.

`signUpPath()` leads to signing up, for an app that takes people who are new. They all go into one organization with `hallkeep app sign-up notes --owner ops@example.com`, or [each into one of their own](../../docs/apps/README.md#customers-who-sign-up-by-themselves) with `--own --keeps-apart`.

## A page that is seen again

**`cache-control: no-store` belongs on every page behind signing in, and is not enough.** With it, no browser shows a page again once somebody signed out in this app or went over to another customer there. Chromium keeps such a page all the same, and its button Back shows it as it was, for as long as none of your app's cookies changed (tried with 161). None does when they sign out in Hallkeep itself or in another app, or lose the app. A page that stays open in a tab does not know it either.

So each page asks again. React's provider, below, does it by itself. Without React, put this into every page behind signing in, with `who` written as text:

```html
<script src="/back.js" data-who="${session.person.sub}"></script>
```

It is a script of its own. In a module or a bundle `document.currentScript` is null: write `data-who` at `<html>` there, and take it from `document.documentElement.dataset`.

```js
// back.js
const { who } = document.currentScript.dataset;
function again() {
  document.documentElement.hidden = true;
  location.replace(location.href.split("#")[0]); // reload() would send a form again, as whoever is there now
}
addEventListener("pageshow", (event) => event.persisted && again());
document.addEventListener("visibilitychange", async () => {
  if (document.hidden) return;
  const answer = await fetch("/auth/me", { cache: "no-store" }).catch(() => undefined);
  if (!answer?.ok) return; // that says nothing about who is there
  const { visitor } = await answer.json();
  if (visitor?.person.sub !== who) again();
});
```

The page is fetched again when somebody comes back to its tab and it is no longer theirs. When it is still the same person, what they typed there stays. A page that Back shows from what the browser kept is always fetched again, and what was typed in it is gone. The server decides either way.

## What you get

- `session.person` has `sub`, `name`, `email` and `emailVerified`. `sub` never changes. `email` is there only when Hallkeep knows that the address is theirs, and another organization can show another one.
- Every five minutes `session` asks Hallkeep again whether the person may still be there, and which roles they have. **A role that was taken away can work for those five minutes,** since Hallkeep tells an app at once only of whoever lost it altogether. `refresh(request)` asks now: call it before what cannot be undone, and not for every request. Several calls at one moment for one person, from several copies of the app, can sign that person out. On Workers, each request counts as a copy. When Hallkeep does not answer, or does not say which roles they have by now, both throw a `HallkeepError` with the code `unavailable`, and the app keeps the sign-in. If Hallkeep did answer and the answer was lost both times it was asked, Hallkeep may end the sign-in when the person comes back more than 30 seconds later, and they sign in again.
- `signInPath("/reports")` comes back to that path. Only paths of your app count, and one of more than 2,000 letters leads to the front page.
- Signing out is a `POST` to `signOutPath`. It ends the sign-in at Hallkeep too: for that the browser is sent there with the ID token in the address, so the browser's history and the logs in front of Hallkeep can hold it.
- PKCE, `state` and `nonce` are always on. The browser has one cookie with a sealed id; the tokens are kept in your store, sealed.
- `session.accessToken` is left out when a session is copied or made into JSON, so that it does not end up in a page.
- What is wrong with the settings goes to the console, or to `log`, and visitors read only that something is.

## React

`@hallkeep/js/react` is for the pages, and the server stays as it is above. Hand each page `hallkeep.forBrowser(session)`: who is there, at which organization, with which roles, and no token.

```tsx
import { HallkeepProvider, SignIn, SignOut, SwitchOrganization, useSession } from "@hallkeep/js/react";

function Page() {
  const session = useSession<"editor">();
  if (!session) return <SignIn returnTo="/notes" />;
  return (
    <>
      <p>{session.person.name} at {session.organization.title}</p>
      {session.hasRole("editor") && <button>Write</button>}
      <SwitchOrganization /> <SignOut />
    </>
  );
}

// `from` is what `hallkeep.forBrowser(session)` gave on the server
<HallkeepProvider from={from}><Page /></HallkeepProvider>
```

Send every page that has it in it with `cache-control: no-store`. The provider asks again when Back shows a page, and until the answer is there it is the page of whoever was there last.

**What a page knows decides what is shown, and never what is allowed.** Anybody can change what their own browser says, so the server looks at `session` and its roles each time.

A browser has one sign-in, and another tab can go over to another customer. So each time somebody comes back to a tab, the provider asks `/auth/me` who is there. When that is somebody else, or the same person at another organization, the page is covered, with the way back. Your own words go into `cover`. What the same person typed is there again once they are back; of a page of anybody else nothing is left. When the app does not answer, the page stays as it is.

**The cover hides, and stops nothing.** What a page does by itself, such as saving what was typed, goes on under it, so each address that it asks names the organization (`/api/o/<id>/notes`), and the server gives that to `session`. A dialog that is drawn outside of the provider, as with `createPortal` into `document.body`, stays in sight above it: draw it inside, or close it when your `cover` is shown.

- `/auth/me` is one request to your app, so a policy for the page (`Content-Security-Policy`) needs `connect-src 'self'`, and `form-action` has to name your app and Hallkeep's address.
- When the JSON of `forBrowser` stands in a `<script>` of the page, write each `<` in it as `\u003c`: a customer's title could end the script.

## An API

Send `session.accessToken` from your server as `Authorization: Bearer ...`, and check it in the API:

```ts
import { HallkeepError, tokenCheck } from "@hallkeep/js";

const check = tokenCheck({ issuer: "https://login.example.com", clientId: "..." }); // of the app that sends the token

try {
  const { sub, organization } = await check(request, { organization: idFromTheAddress });
} catch (error) {
  if (error instanceof HallkeepError) return error.response(); // 401, or 503
  throw error;
}
```

It refuses a token of another app or issuer, one that has ended, an ID token, and one of a sign-in at another organization than you ask for. **Take the organization from the token and never from a header beside it.**

The check asks nobody, so it knows no roles, and a token works until it ends, five minutes at most, also after a sign-out. For what a role decides, `tokenWho({ issuer, clientId, roles: ["editor"] })` checks the token and then asks Hallkeep: it gives `person`, `organization`, `roles` and `hasRole` as they are now, for one request to Hallkeep each time.

## The store

Three functions: `get`, `set` with a time to keep, and `delete`. A `get` must give what the last `set` wrote, from every copy of your app. A database or Redis does. **Workers KV does not**: it can be a minute behind, hands out a refresh token that was used already, and Hallkeep ends the sign-in for that.

## What it does not do yet

- Groups. An organization makes its own, and one of a customer's could be called `admins`: use roles, which are yours.
- Two sign-ins of one browser at once, such as two customers side by side.
- Telling the app that a role was changed.
- Apps without a client secret, such as one that is only code in a browser.
- An app under a path, such as `https://example.com/notes`.
- A new `secret` without signing everyone out.
- A store for Redis or a database: write the three functions.
- A sign-in lasts 30 days at most.

## What it is built on

[openid-client](https://github.com/panva/openid-client) speaks OpenID Connect, and [jose](https://github.com/panva/jose) checks signatures and seals the cookie. Both are MIT, run on all three runtimes without native code, and are published with a record of the build that made them. openid-client is certified by the OpenID Foundation as a relying party, and has been released since 2016. Nothing of the protocol or the cryptography is written here.
