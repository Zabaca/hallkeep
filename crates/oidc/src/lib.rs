//! OpenID Connect, the connection most apps use: discovery, the published keys, and the routes that
//! turn a sign-in into a code and a code into tokens. It exports its routes for `hallkeep` to
//! mount. It depends on `core`, and on `keys` to sign; never on `store`, `signin` or `api`. What it
//! reads and writes goes through traits in `core`.
