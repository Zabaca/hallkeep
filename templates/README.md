# App templates

What Hallkeep knows about connecting one well-known product: one JSON file for each in [`apps/`](apps), in the shape of [`schema.json`](schema.json). An app is added from one by `hallkeep app add --template`, by the agents' tool `add_app`, by a [file of settings](../docs/configuration-files/README.md) and by `POST .../apps`: what the file here says stands for whatever was not given, and then is checked as if it had been typed. `hallkeep import authentik look` reads from them where an app has its issuer, client id and secret, for whoever [moves in](../docs/moving/README.md). The console's picker and the docs pages are the rest of [ticket 35](../docs/tickets/35-app-templates.md).

One function makes the app of a template: `Template::app` in [`crates/config/src/templates.rs`](../crates/config/src/templates.rs), and for SAML `Template::saml_app` in [`templates/saml.rs`](../crates/config/src/templates/saml.rs), which the API, the command and the agents' tool offer; the console and a file of settings do not yet. The files are built into the program, so a new or changed one is there with the next build. Provisioning adds its fields there.

A file says, in the order in which somebody needs it:

| Field | What it says |
|---|---|
| `plan` | Whether single sign-on has to be paid for, and by which plan |
| `blanks` | What the admin fills in, such as `{app_url}`, each with one sentence that says where to find it |
| `connections` | The ways to connect, the one to take first. `add` is what Hallkeep is told, `settings` what to put where in the product, `reads` the claims that it reads. With SAML, `add` also says what the product is told of a person, and `first` what has to be so before somebody begins |
| `provisioning` | SCIM, as the product has it |
| `notes`, `unknown` | What costs an hour if nobody says it, and what was looked for and not found |
| `sources`, `checked` | Where each thing was read and on which day, and whether anybody signed in with it |

In a value, `{name}` is a blank of the file or one of Hallkeep's own: `{issuer}`, `{client_id}`, `{client_secret}`, `{discovery_address}`, `{authorization_address}`, `{token_address}`, `{userinfo_address}`, `{keys_address}`, `{sign_out_address}`, and for SAML `{saml_sso_address}`, `{saml_issuer}`, `{saml_certificate}`, `{saml_certificate_base64}` (without the lines that begin and end it) and `{saml_metadata_address}`.

A blank that stands inside an address, in its host name or its path, has a `pattern`, which the whole value has to match, so that no value can name another host or another path. The finished address is read once more, as a browser reads it, and refused when it leads elsewhere than the template says. A blank can have a `usual` value, taken when nothing is given, and one that takes `several` addresses stands among the addresses alone. After a blank that is a whole address comes only `/` or nothing. `{app_url}` may be given without `https://`, loses a slash at its end, and is where the page with a person's apps then leads; any other whole address is taken letter for letter, since the app compares it so.

A setting is needed unless it says `optional`. Needed are the fewest that somebody has to fill in for signing in to work; what the product already has right, and what is only nicer, is optional. A picker shows the needed ones first.

`hallkeep` in a connection is `ready`, `not_yet` (it waits for something planned) or `no` (Hallkeep cannot do something that the product needs, and `why` says what). A product that sends no PKCE is `ready` all the same: it is added with `pkce_required` false, and `why` says so. `ready` means that by what was read nothing is missing. It does not mean that somebody tried it: `checked.kind` says `tried` only for a template that somebody signed in with.

## Writing one

- **Invent nothing.** Every path, name and label comes from the product's own documentation or source, with its address in `sources`. What you did not find goes into `unknown`, with where you looked. A wrong redirect address costs somebody an hour, a missing one a minute.
- **Nothing is taken from another login server's** documentation or code, and there are no logos or pictures.
- Write settings in the product's words, and the rest in ours ([`CONTEXT.md`](../CONTEXT.md)).
- Whatever turns the product's old way of signing in off comes last, says that it does, and says the way back.
- Where signing in sets a person's role or groups anew each time, say what is taken away.
- With SAML, set at least one attribute: several apps and libraries refuse an answer with none. A template never has a product told groups or roles, and turns no check off.
- Before `ready`, find out where the product reads the address. Userinfo has it. Hallkeep's ID token has it only when the product asks for it by name (the parameter `claims`) or the app has `profile_in_id_token` on. Set that when the product reads only the ID token, or does not say where it reads; in the second case say so in `unknown` too.

`scripts/try-app <name>` connects one app, in containers, by what its template says, and signs in with a real browser: the owner gets in, somebody who was not chosen is kept out, and an admin of the app gets back in while Hallkeep is stopped. It is run by hand. A template that it passed says `tried`, with the version and the day; what the try needed beyond the template is written into the template. A try makes its certificates from an authority of its own, and the files of each try say how its app was told of that authority.

`scripts/test-templates` checks every file, without the network, and is part of `scripts/check`. `scripts/template-links` asks whether the sources are still there; it runs every week, and by hand.
