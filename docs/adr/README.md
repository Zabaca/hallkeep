# Decisions

One file per decision, numbered in the order they were recorded. When one is written and how: [docs/agents/domain.md](../agents/domain.md). Terms are used as [CONTEXT.md](../../CONTEXT.md) defines them.

| ADR | Decision |
|---|---|
| [0001](0001-one-core-serves-company-login-and-app-login.md) | One core serves company login and app login, and company login ships first |
| [0002](0002-everything-belongs-to-an-organization.md) | Everything belongs to an organization, and a person can belong to several |
| [0003](0003-one-rust-program-over-postgres.md) | The server is one Rust program over Postgres, its only store |
| [0004](0004-cryptography-comes-from-established-libraries.md) | Signatures, hashing and token formats come from established libraries |
| [0005](0005-the-console-has-no-private-door.md) | The console has no private door: what it does, the public API does |
| [0006](0006-agents-are-the-main-admins.md) | Agents are the main admins, so configuration is files, a plan and an apply |
| [0007](0007-one-issuer-and-one-access-decision.md) | An installation has one issuer, and one function decides every access |
| [0008](0008-sign-in-pages-are-html-and-the-console-is-a-client.md) | Sign-in pages are HTML from the server, and the console is a separate React client |
| [0009](0009-samael-makes-and-reads-saml.md) | `samael` makes our SAML answers and reads the requests, and CI checks them with `xmlsec1` |
| [0010](0010-samael-reads-a-customers-signed-saml.md) | `samael` reads a customer's signed SAML, and `xmlsec1` judges it in CI |
