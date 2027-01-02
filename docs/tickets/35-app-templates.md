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

## 35b-2. The ten with SAML, on paper (2026-12-28)

Branch `35-saml`, on 32e-4's first part. The pages named below were read on 2026-12-28, but where another day is given.

**Decided by the lead (2026-12-28),** both as proposed at the end: Microsoft 365 stays not offered, with its reason in the file and in the picker, and no SHA-1 is added. `GET .../templates/{template}` tells what to put where before the app is there; it only reads and never makes the certificate's key. For the parts that follow, also:

- A blank that stands in an address decides where people's sign-ins are sent: one label of a host, one step of a path, and the finished address is read again.
- While a key is being replaced, the values shown are those that will sign for a new app, and it says so.
- A template opens nothing that adding by hand would not: the same permissions, the same waiting for a person when an agent does it, nobody chosen beforehand.
- Where the app's page does not say that it takes an answer that was not asked for, the person adding it reads that this was not checked.
- What costs money there, or needs people there first, is said before the first step.

### What a template with SAML sets

- **The app's id and address:** fixed, made from a blank, or asked for, where the app shows them itself. A blank can take several addresses, the usual one first (AWS gives several).
- **The kind of name** (`naming`) and **the attributes,** each by the app's name for it and filled from one of Hallkeep's sources. Each template sets at least one, since python3-saml and apps like it refuse an answer with none. None sets `groups` or `roles`: an app gives rights by them, and whoever adds it chooses.
- **Signed:** both parts, as usual, for all. None refuses either. `checks_requests` stays off.
- **`answers_anyway`:** none of the ten. No page says that its app asks for a way of signing in or a kind of name that it does not get. The schema has no field for it, so no template can turn it on.
- **`needs_full_name`:** none. (An earlier reading here said Atlassian; its page marks only the internal id as required.)
- **Where it opens:** GitHub, Slack and HubSpot have a page that begins signing in. The others are opened from my apps by an answer that was not asked for; that each takes one is not checked.

| App | What somebody gives | Id and address | Name, from | Attributes |
|---|---|---|---|---|
| Slack | workspace's name | `https://slack.com`, `https://{workspace}.slack.com/sso/saml` | persistent, `permanent_id`, within `{workspace}.slack.com`, meant for `https://slack.com` | `User.Email`, `first_name`, `last_name` |
| GitHub | organization's name | `https://github.com/orgs/{organization}`, `.../saml/consume` | persistent, `permanent_id` | `emails` |
| Atlassian | its two addresses | asked | email, address | `.../claims/name` (`permanent_id`), `.../claims/givenname`, `.../claims/surname` |
| Notion | its ACS URL | `https://notion.com/sso/saml` unless it shows another; asked | email, address | `emailAddress`, `firstName`, `lastName` |
| Zoom | vanity name, then what its metadata says | asked | email, address | `urn:oid:0.9.2342.19200300.100.1.3`, `urn:oid:2.5.4.42`, `urn:oid:2.5.4.4` |
| Figma | its two addresses | asked | email, address | `givenName`, `familyName`, `displayName` |
| Linear | its ACS URL and entity ID | asked | email, address | `name`, `firstName`, `lastName` |
| HubSpot | "Audience URI" and "Sign on URL" | asked | email, address | `email` |
| AWS IAM Identity Center | what its metadata file says | asked, several | email, address | `email` |
| Microsoft 365 | the domain | `urn:federation:MicrosoftOnline`, `https://login.microsoftonline.com/login.srf` | persistent, `permanent_id` | `IDPEmail` (the address) |
| Any app with SAML | its two addresses, or its metadata | asked | email, address | `email`, `name` |

Nothing fills Slack's `User.Username`, Notion's `profilePhoto` or Figma's `title`: they are left out.

### Whose metadata, and how ours goes in

| App | Theirs | Ours |
|---|---|---|
| Slack, Figma, HubSpot | none | three values by hand (HubSpot also takes a file) |
| GitHub | at `.../saml/metadata`, not needed | by hand |
| Atlassian | none; it shows its addresses **after ours are saved** | by hand |
| Notion, Linear | none; the ACS URL stands on the setup page | by our metadata's address, or its text |
| Zoom | at `https://{vanity}.zoom.us/saml/metadata/sp`, **after ours are saved** | by hand, the certificate without its first and last line |
| AWS | a file that it gives first | by file: what is at our address, saved |
| Microsoft 365 | published, not needed | by hand, in PowerShell |

So **our values are shown before the app is added.** They are the same for every app of an organization. The certificate is there only once there is a key: where there is none yet, the list says so and offers to make it (`hallkeep saml new-key`).

### What is put where, in the app's order

| App | Settings | Page |
|---|---|---|
| Slack | SSO & authentication > Configure SAML: "SAML 2.0 Endpoint URL", "Identity Provider Issuer URL", "Service Provider Issuer URL", "x.509 Certificate" | [custom SAML](https://slack.com/help/articles/205168057-Custom-SAML-single-sign-on); of these labels today's page names the certificate alone, the rest were read 2026-12-27 |
| GitHub | Authentication security > Enable SAML: "Sign on URL", "Issuer", "Public Certificate", "Signature Method and Digest Method" (RSA-SHA256, SHA256) | [reference](https://docs.github.com/en/enterprise-cloud@latest/admin/managing-iam/iam-configuration-reference/saml-configuration-reference); labels read 2026-12-27 |
| Atlassian | "Identity provider Entity ID", "Identity provider SSO URL", "Public x509 Certificate", Save; then "Service provider entity URL" and "Service provider assertion consumer service URL" come back to Hallkeep | [page](https://support.atlassian.com/security-and-access-policies/docs/configure-saml-single-sign-on-with-an-identity-provider/) |
| Notion | Settings > Identity > Enable SAML SSO: copy "ACS URL", then "IdP metadata URL" | [page](https://www.notion.com/help/saml-sso-configuration), [values](https://www.notion.com/help/set-up-identity-provider-for-saml-sso) |
| Zoom | "Sign-in page URL", "Identity Provider Certificate", "Issuer (IDP Entity ID)", "Binding" (HTTP Redirect), "Signature Hash Algorithm" (SHA-256) | [page](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0060673) |
| Figma | copy the two under "Your configuration details are"; "IdP Entity ID", "IdP SSO Target URL", "Signing certificate" | [custom SAML](https://help.figma.com/hc/en-us/articles/360040047774), [guide](https://help.figma.com/hc/en-us/articles/360040532333) |
| Linear | Security > SAML & SCIM > Configure: copy what it shows, then the metadata URL | [page](https://linear.app/docs/saml-and-access-control) |
| HubSpot | copy "Audience URI" and "Sign on URL"; "Identity Provider Identifier or Issuer URL", "Identity Provider Single Sign-On URL", "X.509 Certificate" with its first and last lines | [page](https://knowledge.hubspot.com/account-security/set-up-single-sign-on-sso) |
| AWS | Settings > Identity source > Change > External identity provider: "Download metadata file", upload ours under "Identity provider metadata", then ACCEPT | [steps](https://docs.aws.amazon.com/singlesignon/latest/userguide/how-to-connect-idp.html), [rules](https://docs.aws.amazon.com/singlesignon/latest/userguide/other-idps.html) |
| Microsoft 365 | `New-MgDomainFederationConfiguration`: `DomainId`, `IssuerUri`, `PassiveSignInUri`, `SigningCertificate`, `PreferredAuthenticationProtocol` saml | [page](https://learn.microsoft.com/en-us/entra/identity/hybrid/connect/how-to-connect-fed-saml-idp) |

What turns single sign-on on, or requires it, stays last, with the way back, as the templates say now.

### Said before somebody begins

| App | Besides SAML |
|---|---|
| Slack | Business+ or Enterprise. A name that never changes: Hallkeep's permanent id. |
| GitHub | Enterprise Cloud. Download the recovery codes. A name that never changes: the permanent id. |
| Atlassian | Guard Standard. A domain proved to be yours. An id that never changes: the permanent id. |
| Notion | Business or Enterprise. A verified domain. |
| Zoom | Business, Education or Enterprise, with an approved vanity URL. |
| Figma | Organization, Enterprise, Government or Education. Your email domains registered: others cannot use SAML. |
| Linear | Enterprise. The domain proved with a TXT record. |
| HubSpot | Professional or Enterprise, a super admin. People there already, by the same address. |
| AWS | **Everybody has to be there first,** with their address as the Username (33e makes them). Changing the identity source can remove who was assigned to what. |
| Microsoft 365 | A domain of your own. **Everybody has to be there first,** with their address as userPrincipalName and an ImmutableID that Hallkeep is given for each (`hallkeep saml give-id`). Web programs and a few mail programs only. Turning it back gives everybody a new password. |

### The parts, each under 1,500 lines without tests

| | What | About |
|---|---|---|
| 1 | The schema, the eleven files and their reading: `naming`, attributes with their sources, what is said before (`first`), a blank's usual value (Notion) and several addresses in one (AWS), `{saml_certificate_base64}`. A test makes of each ready one the connection that the API would be given. Nothing is offered yet. | 600, and the files |
| 2 | Adding by the command, the API and the agents' tool: `template` and `blanks` make `saml`. A new `GET .../templates/{template}` says what to put where before the app is there, and `hallkeep app templates NAME` prints it. No migration. | 900 |
| 3 | The console's picker: ours first, the certificate made where there is none, theirs, then the last step; their metadata read into the fields. | 700 |
| 4 | Files, on 32e-4's second part: a template counts when the app is made and never after. | 200 |

### How each is tried, with no account anywhere

- **A stand-in for each of the ten:** the python3-saml app of `scripts/test-saml`, set up from a table in the test that is written from their pages and not from the template: id, address, kind of name, qualifiers, attribute names, what is signed, with what. It shows that our answer is what their page asks for. It shows nothing of the real service, its screens or its labels: **all ten stay `read`** and say so.
- **Any app with SAML** is signed in to for real, in containers: mod_auth_mellon and GitLab's SAML. That one can say `tried`.

### For the lead to decide

- **Microsoft 365:** its page says that SHA-1 alone is accepted, and in the same place to use something stronger. Hallkeep signs with SHA-256 alone. Proposed: it stays not offered, with this as its reason, until somebody has tried it with a domain that may be lost for two hours. Offered untried, a wrong guess locks a whole domain out.

### Result, part 1 (2026-12-28): the data and its reading

- `templates/schema.json` has one shape for SAML: `add` (`id`, `addresses`, `naming`, `attributes` by their sources, `launch_address`), `first`, `metadata_address`; a blank can have a `usual` value or take `several` addresses. It has no field for `answers_anyway`, `checks_requests` or `signed`, and takes no `groups` or `roles`; the reading in Rust refuses those two as well.
- Ten templates are `ready`: the nine and any app with SAML. Microsoft 365 is `no`, and its reason is what a picker shows. GitLab, Nextcloud and Google Workspace take the new shape and stay `not_yet`: OpenID Connect is their way.
- `Template::saml_app` in `crates/config` makes the connection and `FilledSaml::told` the settings. **Nothing calls them yet:** adding from these templates answers as before.
- **The addresses:** a blank in a host is one label and one in a path one step, by its pattern. The finished address is then read again (`astray` in `templates.rs`), for OpenID Connect too, whose templates had the patterns and no second reading.
- Each ready one is held, from its examples, to the same `fits` as an app that is typed. **All stay `read`:** nothing was tried with any app.

### Result, part 2 (2026-12-28): adding

- `template` with `blanks` makes an app with SAML by the API, `hallkeep app add` and the agents' `add_app`. It is the request that somebody would type: the same permissions, the same waiting for a person (a second Slack workspace waits, since every one has the one id), nobody chosen. What is sent beside it counts.
- `GET .../templates/{template}` (`hallkeep app templates NAME`; `what_is_here` with `what=templates` and `search`) says what to put where before the app is there: what has to be so first, our addresses and the certificate that signs now. **It only reads:** where there is no key it says so and how one is made, and the value is empty. While a key is being replaced it says that too.
- The list of templates says `connects_with` (`oidc`, `saml` or nothing). A blank says a `usual` value and whether it takes `several`.
- A blank that would send sign-ins elsewhere is refused (R56). So is `oidc` sent with a template that uses SAML.
- **After the first part's reading:** Slack's blank takes `NAME.enterprise` too, by which an Enterprise organization's addresses are made. `saml_app` asks the check of any app with SAML itself, and what it refuses is told at the blank; a comma or a semicolon between two addresses is refused. Zoom, Slack, Atlassian and Notion say more of what comes before, what comes last and who gets back in.
- **Not yet:** the console's form (part 3, below), and a file of settings that names one is refused with the command to use instead (part 4).

### Result, part 3 (2026-12-28): the console

- The picker offers the nine; Microsoft 365 stays "Cannot be added yet", with why. Any app with SAML is not offered there: its page is ticket 32g's.
- **The page's order** is what has to be so first, then what goes into the app, then what is filled in here. Where there is no certificate a button makes it; adding the app makes it too. What was typed is kept in the tab across going away and loading again.
- An app that hands out a file or a link that describes it can have the addresses filled in from it. Nothing is saved by reading it, and the person is told to look at them.
- How an app is connected is under Advanced on its page. What both pages need is in `console/src/apps/saml`.
- Our own words on these pages do not say SAML; an app's own menu and field names do, where they are quoted.
- **Walked** in Chromium, Firefox, WebKit and by keyboard, at a phone's width and a desk's, light and dark. **Not tried with any app:** all stay `read`.
- **After the first reading, the order:** every sign-in from an app is refused until it is added here, so the page, `hallkeep app templates` and the agents' `what_is_here` say first that nothing is tested, confirmed or required there before. What is done in the app last is `once_added` in its template, said once it is added. Access is asked for where it can be given: at the last step, and after. It can be days until the last thing is done, so the add page has it too, as a third section, for whoever comes back in another tab.
- The page says what the server says: that another app has the id, with the way to say that it is another account; what a file that was read asks for; and why one is refused.

### Result, part 4 (2026-12-28): files

- A file of settings adds an app with SAML by `template` and `blanks`, through the function that the command and the API go by. What a table `saml` says beside them counts before the template, setting by setting. **The template counts when the app is made and never after,** as for one with OpenID Connect.
- What is filled in is held by the server to the checks of a connection that is written out, and told at `blanks`.
- A setting of OpenID Connect beside such a template is refused where it stands, and so is a table `saml` beside a template that connects by OpenID Connect.
- **Not in a plan:** what the template says has to be so in the app first (`first`), and that "My apps" may not open one that has no page to begin at. The command and `hallkeep app templates NAME` say them.
- **GitLab's SAML way is `ready`,** by what was tried with it. A GitLab by template is still connected by OpenID Connect.
- **Joining by address:** the setting by which GitLab gives an account to whoever has its address is warned of before any setting is read, and its note begins with leaving it out. An OpenID Connect way has a `first` for that. Portainer, Proxmox VE, Tailscale, Cloudflare, Google Workspace, Immich and Vaultwarden say what becomes of an old account when an address goes to somebody new.
- **A plan that was to add an app of a template is done already only when that app is there as the template would have made it.** A template says nothing of an app that is there, so an app of the name that somebody added by hand while the plan waited was called done. It now counts as a change since the plan was made. For OpenID Connect too.
- **The kind of name** of a template stands only where the file leaves unsaid where names come from, or says the same place. A plan that takes another kind says which, also when it is the usual one.
- **After `apply`,** the note of new apps with SAML sends whoever reads it to the template, for what has to be so in the app first. It no longer says that most apps take the metadata address. An agent's `apply_plan` says that a person still has to set the apps up.
- **Apps with OpenID Connect from a file** (2027-01-01): `hallkeep apply` names `hallkeep app templates NAME` for them, which prints settings and notes for both ways. For OpenID Connect the command has them from its own templates, since the API's `in_the_app` there is null. After a yes, the page of the approval and `what_is_here` with `waiting` say what is left to do in new apps, and at the proxies of new front checks, for as long as the plan is kept, a day.
- **Not held by a test of a real template:** `needs_full_name` from a SAML template, which none of them asks for; a test turns it on by hand.
- **Left for after part 3:** the console drops `first` once an app is added.

## Build

- **One data file for an app,** with a JSON Schema: name, how it connects, address patterns with what has to be filled in, its attribute names, what our values are called on its settings page and where that page is, the plan it needs, provisioning and its habits (33), links to its own docs, when it was last checked, against which version and by which kind of check.
- **The 25 and two general ones.** The app's own documentation is the source for every value, with its address in the file. What was signed in to for real says so; what was only read says that. Never the other way round.
- **Really tried** in containers: Grafana, Gitea, Nextcloud, GitLab, Immich, Paperless-ngx, Vaultwarden, Portainer and Jellyfin behind the front check, as far as they run without a licence.
- Our own pictures or none: no logos that we have no right to.
- Docs pages are made from the same files. A dead link or a wrong shape fails CI; links are checked weekly.
- An app that needs a paid plan says so before anyone starts.

## Done when

Each of the containers above is connected by its template alone, by a script that uses only what the page says. An agent adds one through MCP by name.

**From 35c:** what a template says of a first and a last name (`needs_full_name`) is set when the app is made. An app keeps its template's name since 0069 ([35c](35c-first-and-last-name.md#an-app-keeps-its-templates-name-0069)).
