//! The one API for changing an organization, used alike by the console, the command and agents
//! (ADR 0005), with its OpenAPI description. It exports its routes for `hallkeep` to mount. It
//! depends on `core`, and on `keys` for the keys callers show; never on `store`, `oidc` or
//! `signin`. What it reads and writes goes through traits in `core`.
