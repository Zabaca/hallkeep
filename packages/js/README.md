# @hallkeep/js

Sign people in to a TypeScript app with Hallkeep, on Node 22 and later, Bun and Cloudflare Workers. It is for code that runs on a server. It is not on npm yet: build it with `bun install && bun run build`, and depend on it by path (`"@hallkeep/js": "file:../hallkeep/packages/js"`).

## 1. Tell Hallkeep of the app

```sh
hallkeep app add notes --title Notes \
  --redirect http://localhost:3000/auth/callback \
  --logout http://localhost:3000/ \
  --tell-sign-out http://localhost:3000/auth/backchannel \
  --offline-access
hallkeep access grant --app notes --person robin@example.com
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
});

const escaped = (text: string) => text.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

async function app(request: Request): Promise<Response> {
  try {
    const answer = await hallkeep.handle(request); // the routes under /auth
    if (answer) return answer;

    const session = await hallkeep.session(request); // who is this
    const html = session
      ? `<p>Hello ${escaped(session.person.name ?? "")}</p>
         <form method="post" action="${hallkeep.signOutPath}"><button>Sign out</button></form>`
      : `<a href="${hallkeep.signInPath("/")}">Sign in</a>`;
    return new Response(html, { headers: { "content-type": "text/html; charset=utf-8" } });
  } catch (error) {
    if (error instanceof HallkeepError) return error.response(); // such as: Hallkeep did not answer
    throw error;
  }
}
```

On **Bun**:

```ts
Bun.serve({ port: 3000, fetch: app });
```

On **Node** (read a request's body nowhere before `toRequest`):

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

On **Workers**, keep the sign-ins in Durable Objects, and make `hallkeep` once for each isolate:

```ts
import { createHallkeep, type Hallkeep } from "@hallkeep/js";
import { durableStore, HallkeepStore } from "@hallkeep/js/workers";

export { HallkeepStore };
let hallkeep: Hallkeep | undefined;

export default {
  fetch(request: Request, env: Env) {
    hallkeep ??= createHallkeep({ /* as above, from env */ store: durableStore(env.HALLKEEP) });
    // as `app` above
  },
};
```

```jsonc
// wrangler.jsonc
"durable_objects": { "bindings": [{ "name": "HALLKEEP", "class_name": "HallkeepStore" }] },
"migrations": [{ "tag": "v1", "new_sqlite_classes": ["HallkeepStore"] }]
```

**Safari, on your own machine:** it drops `Secure` cookies on `http://localhost`, so signing in fails there. Try your app in Chrome or Firefox, or serve it over `https` on your machine and give that address as `url` and to Hallkeep.

## What you get

- `session.person` has `sub`, `name`, `email` and `emailVerified`. Keep `sub` as who they are: it never changes. `email` is there only when Hallkeep knows that the address is theirs.
- Every five minutes `session` asks Hallkeep again whether the person may still be there. `refresh(request)` asks at once. When Hallkeep does not answer, both throw a `HallkeepError` with the code `unavailable`, and the app keeps the sign-in. If Hallkeep did answer and the answer was lost both times it was asked, Hallkeep may end the sign-in when the person comes back more than 30 seconds later, and they sign in again.
- `signInPath("/reports")` comes back to that path. Only paths of your app count.
- Signing out is a `POST` to `signOutPath`. It ends the sign-in at Hallkeep too: for that the browser is sent there with the ID token in the address, so the browser's history and the logs in front of Hallkeep can hold it.
- PKCE, `state` and `nonce` are always on. The browser has one cookie with a sealed id; the tokens are kept in your store, sealed.

## An API

Send `session.accessToken` from your server as `Authorization: Bearer ...`, and check it in the API:

```ts
import { HallkeepError, tokenCheck } from "@hallkeep/js";

const check = tokenCheck({ issuer: "https://login.example.com", clientId: "..." });

try {
  const { sub, scopes } = await check(request);
} catch (error) {
  if (error instanceof HallkeepError) return error.response(); // 401, or 503
  throw error;
}
```

It refuses a token of another app or issuer, one that has ended, and an ID token.

## The store

Three functions: `get`, `set` with a time to keep, and `delete`. A `get` must give what the last `set` wrote, from every copy of your app. A database or Redis does. **Workers KV does not**: it can be a minute behind, hands out a refresh token that was used already, and Hallkeep ends the sign-in for that.

## What it does not do yet

- Roles, groups and organizations.
- Anything for React or for code in a browser, and apps without a client secret.
- An app under a path, such as `https://example.com/notes`.
- A new `secret` without signing everyone out.
- A store for Redis or a database: write the three functions.
- The check of a token does not ask Hallkeep, so a token works until it ends, five minutes at most, also after a sign-out.
- A sign-in lasts 30 days at most.

## What it is built on

[openid-client](https://github.com/panva/openid-client) speaks OpenID Connect, and [jose](https://github.com/panva/jose) checks signatures and seals the cookie. Both are MIT, run on all three runtimes without native code, and are published with a record of the build that made them. openid-client is certified by the OpenID Foundation as a relying party, and has been released since 2016. Nothing of the protocol or the cryptography is written here.
