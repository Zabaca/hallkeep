//! The commands that talk to a running Hallkeep over its API, as any other program would: adding an
//! app, giving access, reading the audit log. The `hallkeep` program offers them beside the
//! commands that run on the server's own machine. It depends on `core` for the shared types and on
//! no other crate of ours, so it can do nothing the API does not allow.
