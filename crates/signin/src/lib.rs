//! The pages on which a person proves who they are: setup, passkeys, sign-in, sign-out, and the
//! errors people see on the way. They are plain HTML made on the server (ADR 0008). It exports its
//! routes for `hallkeep` to mount. It depends on `core`, and on `keys` for tokens; never on
//! `store`, `oidc` or `api`. What it reads and writes goes through traits in `core`.
