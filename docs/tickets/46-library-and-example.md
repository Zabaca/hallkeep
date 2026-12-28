# 46. A library for apps, and an example

**Outcome:** a developer, or their agent, adds sign-in with organizations to a TypeScript app in one sitting.

**Read:** results of 06, 11, 41, 42.

**Owns:** `packages/js`, `examples/app`.

## Build

- **A small library** over a well-known OpenID Connect one, not a new protocol: sign in, sign out, who is this, which organization, does this role apply, refresh, and checking a token in an API. For servers first (Node, Bun, Workers), a thin part for React. Tokens stay on the server and the browser has a cookie.
- **The example app:** a small tool with two customers, roles, inviting a colleague, the customer's own admin pages, signing out everywhere. Up with one command, and it is what the browser tests run against.
- **A page for developers** and one for their agents, tested: a fresh agent adds sign-in to an app that has none, with only the docs, and the transcript is in the Result.
- Not published to npm: that is the owner's to say.

## Done when

The example's browser tests pass in CI, a sign-out in Hallkeep ends the example's session, and the fresh agent finished without help.

## Result of 46a

The library, over what 11 has. The React part, the example app, the pages for developers and agents, roles and organizations are 46b.

- **Built on** openid-client 6.9.1 and jose 6.3.1, both MIT, both by one author (Filip Skokan), with npm's record of the build. openid-client is certified by the OpenID Foundation as a relying party. They run on Node, Bun and Workers with nothing native. Versions are exact in `package.json` and `bun.lock`; nothing in this repository asks for newer ones by itself.
- **Two things openid-client leaves to its caller,** which the library does: it compares issuers as addresses, so the library holds the named text against what Hallkeep says; and it checks an ID token's signature only when told to.
- **The sign-in is kept on the app's server,** in a store that the app gives. The browser has a sealed id. The store must read what it last wrote, so Workers KV will not do: the library has a Durable Object for Workers.
- **Two refreshes at once** send one request from one process on Node and Bun. Across processes, and on Workers, where one request cannot wait for what another began, Hallkeep's same answer within 30 seconds (11) keeps them signed in.
- **What openid-client keeps on an error** can hold the tokens that it read, so the library passes on its words alone.
- **Offline access is required** of the app: without it the library says how to turn it on.
- **An API checks a token by itself,** so one of an ended sign-in works until it ends, five minutes at most.
- `private` in `package.json`: not published.

## For 46b, from the reading of 46a (PR 139)

- Keys that cannot be read when a logout letter comes: 503 and not 400, so that Hallkeep tries again.
- A `return_to` of 3,000 letters makes a cookie over 4,096 bytes, which browsers drop.
- What passes without a word and should not: 43 times one letter as the secret, `path: "login"`, a whole address in `afterSignOut`, a store without `delete`, a store that reads late.
- Problems of the settings are shown to the visitor and logged nowhere; it should be the other way round.
- In the README somebody had to guess: that the command needs a server and a key, what stands for `Bun.escapeHTML` and `Bun.serve` on Node, whose `clientId` an API gives, how secrets reach a Worker.
- Not tried: Cloudflare itself, real Safari, Windows, a change of keys, two real processes.
