# Hallkeep

An open source login server for companies and for the apps they build, written in Rust.

**Status: nothing to run yet.** This repository holds the design and an empty program.

Two uses share one core:

- **Company login** (first): the people in a company sign in once for all the services they use, over OIDC, SAML, or a check in front of services that have no login of their own. When someone leaves, one action ends their access.
- **App login** (second): a developer adds sign-up and sign-in to their own app, for customers who sign themselves up or belong to a business that does.

What it is meant to be, against the servers that exist: set up in minutes, light enough to forget about, and pleasant to administer.

The words used here are defined in [CONTEXT.md](CONTEXT.md), and the decisions so far are in [docs/adr](docs/adr/README.md).

## License

[Apache-2.0](LICENSE)
