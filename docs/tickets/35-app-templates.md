# 35. Templates: the apps people really use

**Outcome:** choosing "Slack" asks for the one thing Slack needs, and then says exactly what to put where.

**Read:** `docs/research/console-and-pages.md` section 5 and its table of 25.

**Owns:** `templates/`, their check, the picker in the console, `hallkeep app add --template`, docs made from them.

## 35a, ahead of the rest

The data alone, since it needs nothing that is not there: the shape (JSON Schema), its check in `scripts/check`, and the files of the apps in the table, each value read in the app's own documentation. No picker, no command, no page, no containers. What stage 4 brings (SAML, provisioning) is described as the app has it, and marked as not possible with Hallkeep yet. Every file says `read` and not `tried`.

### Result of 35a

[`templates/`](../../templates/README.md) holds the schema and 28 files: the table's apps, with Gitea and Forgejo apart, and the two general ones. `scripts/test-templates` checks them without the network and is part of `scripts/check`. `scripts/template-links` asks after the sources; a workflow of its own runs it every week, and no pull request does.

Of the 26 apps, by what was read:

- **14 can be connected today** by OpenID Connect: Google Workspace, Tailscale, Nextcloud, Immich, Jellyfin, Grafana, GitLab, Gitea, Forgejo, Vaultwarden, Paperless-ngx, Proxmox VE, Portainer, Home Assistant.
- **10 wait for SAML** (32): Slack, GitHub, Atlassian, Notion, Zoom, Figma, Linear, HubSpot, AWS IAM Identity Center, Microsoft 365.
- **1 waits for [35b](35b-address-in-the-id-token.md):** the Cloudflare dashboard, which reads the address from the ID token only.
- **1 does not work:** 1Password, whose apps come back to `onepassword://`, a scheme without a dot, which Hallkeep refuses.

What this says about Hallkeep, for whoever plans next:

- **The address in the ID token** (35b). It is there only when the app asks for it by name. The setting would make the Cloudflare dashboard work, and take the doubt from Google Workspace, Tailscale and 1Password, whose pages do not say where they read it. Their templates should set it when it is there.
- **A scheme of an app's own.** 1Password needs `onepassword://`, which has no dot. Immich's phone app needs `app.immich:///`, which has one, but Immich has a secret, and Hallkeep takes such a scheme only for an app without one. Immich's own override goes round this.
- **`preferred_username`,** which Hallkeep does not send. Jellyfin lets nobody in until it is told to take the address, and the username is then the whole address. Gitea and Forgejo need `USERNAME = email`, which counts for every outside login they have. Home Assistant needs a line in its YAML file, since its form cannot say it. Immich gives a new account no storage label. Vaultwarden and Paperless-ngx get no name for a new account.
- **A claim that an admin can shape.** Immich takes admin or user from a claim with one value, and Immich and Nextcloud take a storage quota from a claim. Hallkeep's `roles` is a list, and it has no quota.
- **For SAML (32).** Slack, Notion, Figma, Linear, Zoom and Atlassian take a first and a last name, and Hallkeep keeps one name. Slack and Microsoft 365 want an identifier that never changes, and Microsoft's is one that its own directory holds.
- **For provisioning (33).** AWS IAM Identity Center and Microsoft 365 let nobody in who is not there already, so SAML alone is not enough for them.

Nobody has signed in with any of them, and no container was started. The hosted services' pages carry no version, so their files have only the day.

### Result of 35-tried

Ten apps were connected for real, in containers, each by its file: Gitea 28.5.0, Forgejo 17.0.5, Nextcloud 35.0.4 (user_oidc 8.13.0), Immich 4.0.1, Paperless-ngx 3.6.3, Vaultwarden 1.38.0, Portainer 2.45.6, Home Assistant 2026.12.3 (auth_oidc 1.4.0), Grafana 13.4.1 and GitLab CE 19.7.0. Their files say `tried`. `scripts/try-app <name>` does one again. It is run by hand and is part of no check.

For each, the owner signed in for the first time, somebody who was not chosen was kept out, and an admin got back in with Hallkeep stopped. In Paperless-ngx with the password form turned off, that takes the setting out and a new start.

What reading alone got wrong or left out:

- **Nextcloud.** The setting for private addresses that the file named is newer than the version of user_oidc it was read for.
- **Paperless-ngx.** Its Django admin is no way back, though its documentation says so. It takes a certificate of one's own authority only with an Authority Key Identifier.
- **GitLab.** A certificate of one's own authority is copied into its folder. Mounted read-only, it stops GitLab from starting.
- **The rest** were mostly the names on their settings screens and how an admin gets back in. Portainer's file held as written.

Not tried: signing out from either side, phone apps, taking access away from somebody who is signed in, and anything that needs a paid plan. Joining an account by its address was tried with Immich only. Jellyfin stays `read`.

No fault in Hallkeep showed. One thing for whoever plans next: its access tokens last five minutes, which the Bitwarden apps take for nearly over, so with Vaultwarden they renew before about every request. It works, and it is noisy.

## 35b-1. Picking one, ahead of SAML (decided 2026-12-28)

What needs nothing of 32e: an app is added from its file by the command (`hallkeep app add --template`), by the tool of the agents, by a file of settings, and by the picker in the console. **Branch `35-pick`, one reviewer.** At most 1,500 lines without tests; else the console's part is a pull request of its own.

- Someone finds "Grafana" by typing, gives the one or two things that it asks for, and is told what to put where, in the words of that app's own settings page, each value with a button that copies it. An app that does not work yet stands there and says why, and is not offered.
- **All four ways make the very same app,** by one function; nothing that a file says goes past the checks that an app added by hand passes. A file is data: nothing in it is run or shown as HTML.
- It says "tried" only of what was signed in to for real, with the version; of the rest it says "read in its documentation".
- Nobody gets in until somebody is chosen, as with every app.
- `scripts/try-app` uses it: what it types by hand today comes from the picker's function, so the ten apps try the whole of it.
- SAML and provisioning (32e, 33) add their fields to the same function later; leave the place, build nothing for them.

### Result, the function and three of the four ways (2026-12-27)

**Where the function is:** `Template::app` in [`crates/config/src/templates.rs`](../../crates/config/src/templates.rs), beside the files, which are built into the program. It takes what was filled in and gives what Hallkeep is told of the app; `Filled::told` gives what to put where in the app. `config` is what both the API and the reading of files are made on. The API puts what the function says in the place of every field that was not sent (`from_template` in `crates/api/src/templates.rs`), and then reads the body as any other, so the command, the agents' tool `add_app` and the console have only `template` and `blanks` to send. A file of settings does the same in `crates/config/src/read.rs`.

**Built:** `GET .../templates`; `template` and `blanks` on `POST .../apps`, whose answer then has `in_the_app`; `hallkeep app templates` and `hallkeep app add --template NAME --blank NAME=VALUE`; `add_app` with `template`, and `what_is_here` with `what=templates`; `template` and `blanks` of `[apps.NAME]` in a file. The console's picker is a pull request of its own: the function and these three ways are 1,349 lines without tests and documents.

**Measured:** `scripts/try-app` now adds each app by its name and address alone, and puts into it what the answer says. All ten tried apps signed in that way. One test adds Grafana by the API, the command, the tool and a file, and finds the four apps the same but for their names and ids.

**Decided while building:**
- A template counts when the app is made, and never after (changed after review). A file that names one for an app that is there changes nothing by it and compares nothing with it: the plan says so at the app, and names the line that would, when the blanks are for another address. Before, an unchanged file could change an app after an upgrade.
- What is given beside a template counts before it, and passes the same rules.
- `{app_url}` may be typed without `https://`. A whole address that was copied from the app, such as Google's redirect address, is taken letter for letter.

**Mended on the way, in the trials alone:** since 94e3dbe9 a key is handed no link of an invitation, so every trial stopped at its second person; and Grafana's and Home Assistant's trials could lose a question to the app's own redirect.

### Result, the console (2026-12-27)

"Add an app" begins with a field for the app's name over the apps that Hallkeep has a template of. "Any app with OpenID Connect" stands first and stays whatever is typed; it leads to the form that was there, which takes the typed name with it. Those that cannot be added yet stand at the end with why, and are not buttons. A template asks for its blanks and who can use the app, says in a sentence what it fills in, and has the name, the ways back and four switches under Advanced. The app's page then lists what to put where, in the app's order, each value with its copy button, the client secret in its place. A walk adds Grafana, Immich and Gitea this way by mouse and by keyboard, with axe at 360 and 1440 px, light and dark.

**Decided while building:**
- The list of templates tells what each fills in (`fills`), so it can be said before the app is made.
- What a template said to put where is kept in the browser's tab for that visit, with the secret cut out of it: nothing ties an app to its template, and on a later visit its page shows the settings of any app. So it does at once when an address of the app is changed, since the list would still say the old one.
- The page of an app made this way does not ask for an address that the app shows: the template has given the ways back.
- `needs_full_name` is set by `Template::app` for every way, so the console does nothing about it.

## Build

- **One data file for an app,** with a JSON Schema: name, how it connects, address patterns with what has to be filled in, its attribute names, what our values are called on its settings page and where that page is, the plan it needs, provisioning and its habits (33), links to its own docs, when it was last checked, against which version and by which kind of check.
- **The 25 and two general ones.** The app's own documentation is the source for every value, with its address in the file. What was signed in to for real says so; what was only read says that. Never the other way round.
- **Really tried** in containers: Grafana, Gitea, Nextcloud, GitLab, Immich, Paperless-ngx, Vaultwarden, Portainer and Jellyfin behind the front check, as far as they run without a licence.
- Our own pictures or none: no logos that we have no right to.
- Docs pages are made from the same files. A dead link or a wrong shape fails CI; links are checked weekly.
- An app that needs a paid plan says so before anyone starts.

## Done when

Each of the containers above is connected by its template alone, by a script that uses only what the page says. An agent adds one through MCP by name.

**From 35c:** a template cannot say that an app needs a first and a last name (`needs_full_name`), since nothing ties an app to its template. The picker sets it when the app is made.
