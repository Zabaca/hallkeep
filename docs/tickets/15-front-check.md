# 15. The front check

**Outcome:** an app that knows nothing of single sign-on is closed to everyone but those chosen, by a proxy asking Hallkeep about each request.

**Read:** ADRs 0004, 0007; `docs/research/architecture-from-rivals.md` section 4; `docs/research/proving-it.md`.

**Owns:** `crates/front-check`; `front_check.rs` in `core`, `store`, `api` and `cli`; `crates/hallkeep/tests/parts/front_check.rs`; examples under `docs/front-check`, `.github/workflows/containers.yml`, `scripts/test-containers`; refusals R15, R16.

## Build

- One address for each proxy's way of asking: nginx `auth_request`, Caddy `forward_auth`, Traefik `forwardAuth`, Envoy `ext_authz` over HTTP. An app is found by its registered host, and never by what a visitor sent if the proxy did not say it.
- **Signing in** goes through the same authorize path as an OIDC app, and ends in a cookie on the app's own host, for that app and that host only. It is worth nothing at Hallkeep or at another app.
- **Every request** asks the decision again. Measure what that costs behind each proxy; nothing about access is cached unless the measurement says it must, and then for the lead to decide.
- **What the app receives:** headers for the person's id, name, address, groups and roles, and one signed token. The examples remove the same headers when a visitor sends them, and a setting checks that a proxy really does so.
- **No path is exempt, and every error refuses.** Two of a rival's holes were here (see the research). What must be open to everyone is left out of the check in the proxy's own configuration, where the proxy alone reads the path; the examples show how. Something that asks for JSON gets 401 and not a redirect. WebSockets work.
- A header that says which proxy may be believed is wrong by default: the operator names the proxy's address or gives it a key. The address to hold against `proxy_networks` is `ConnectedFrom`, which is with each request, and never `CameFrom`, which can be the visitor's.
- Ending a front check, a new key for its proxy and a change of `proxy_networks` count as taking something away (`FrontCheckEnded`, `ProxyKeyMade`, `FrontCheckChanged` with that field), so they go through `take_away`. The type of the signed token is there (`TokenType::FrontCheck`).

## Done when

The same set of tests runs behind the four real proxies in containers, in CI: let in, turned away, access ended between two requests, forged headers, encoded paths that proxy and app read differently, a broken cookie, Hallkeep not answering, two cookies of one name, a very long address.
