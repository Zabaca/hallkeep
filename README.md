# Hallkeep

An open source login server for companies and for the apps they build, written in Rust.

**Status: not ready to use.** What works so far: you set it up, make a passkey, sign in and sign out. You can add apps and say who may open them, from the command or with the API, and people sign in to them with OpenID Connect.

## Try it

You need Rust, an empty Postgres (16 or later), and a browser on the same machine.

```sh
cargo build
target/debug/hallkeep key-ring new key-ring
export HALLKEEP_DATABASE_URL=postgres://name:password@localhost:5432/hallkeep
export HALLKEEP_KEY_RING_FILE=key-ring
export HALLKEEP_PUBLIC_ADDRESS=http://localhost:8080
target/debug/hallkeep serve
```

It prints a link. Open it, name your organization, and make a passkey. Hallkeep prints the link to standard output and keeps it out of its own log. In a container, standard output is usually collected with the logs, so whoever reads those can see it. It is good for one use and for one hour. For anything but trying it out, the public address is an `https` one that stays the same for good, with a proxy in front that speaks `https`. `hallkeep serve --help` lists the settings, and each of them can come from a file too.

**Connections to Postgres.** One copy of Hallkeep opens up to 20, or what `HALLKEEP_DATABASE_CONNECTIONS` says (8 at least). Two fifths are kept for people who sign in. A fifth each is for changes, for what the API reads and for finding out who calls it, so changes and lists, however many, keep nobody from signing in, and no organization has more than half of what the API reads with. Postgres allows 100 in all unless it is set up otherwise, and a small hosted one often far fewer: `SHOW max_connections` tells. Take what it allows, leave out ten for yourself, for commands and for backups, and what other programs use, and divide the rest by the number of copies. Count one copy more, because the old and the new one run side by side during an update. So with 100 and three copies, 20 each is good; with 30 and one copy, give 10.

Then add an app, from another terminal on the same machine with the same variables:

```sh
target/debug/hallkeep key create --owner
export HALLKEEP_SERVER=http://localhost:8080
read -rs HALLKEEP_KEY && export HALLKEEP_KEY    # paste the key here, and press Enter
target/debug/hallkeep app add wiki --redirect https://wiki.example.com/callback
target/debug/hallkeep group add staff
target/debug/hallkeep access grant --app wiki --group staff
target/debug/hallkeep audit
```

`app add` prints what the app's own settings page asks for. An app that takes the address of its login server and finds the rest itself needs only that, the client id and the secret.

`read` waits for the key and shows nothing, so that the key is in no history of the shell. `hallkeep profile save` then keeps both for the next time, in a file that only you can read.

These commands take `--json`, and their exit code says what kind of thing went wrong (`hallkeep --help`). Programs can call the API themselves: a running Hallkeep describes it at `/api/openapi.json`, and [docs/api/openapi.json](docs/api/openapi.json) is the same text.

Two uses share one core:

- **Company login** (first): the people in a company sign in once for all the services they use, over OIDC, SAML, or a check in front of services that have no login of their own. When someone leaves, one action ends their access.
- **App login** (second): a developer adds sign-up and sign-in to their own app, for customers who sign themselves up or belong to a business that does.

What it is meant to be, against the servers that exist: set up in minutes, light enough to forget about, and pleasant to administer.

The words used here are defined in [CONTEXT.md](CONTEXT.md), and the decisions so far are in [docs/adr](docs/adr/README.md).

## License

[Apache-2.0](LICENSE)
