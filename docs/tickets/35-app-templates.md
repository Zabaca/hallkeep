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
- **2 do not work with Hallkeep as it is.** 1Password's apps come back to `onepassword://`, a scheme without a dot, which Hallkeep refuses. The Cloudflare dashboard reads the address from the ID token only.

What this says about Hallkeep, for whoever plans next:

- The ID token holds no address unless the app asks for it by name. A setting for an app like `groups_in_id_token`, for the address, would make Cloudflare work. It would also take the doubt from Google Workspace, Tailscale and 1Password, whose pages do not say where they read it.
- Hallkeep sends no `preferred_username`. Gitea, Forgejo, Jellyfin and Home Assistant each need a setting because of that.
- Immich's phone app comes back to a scheme that Hallkeep refuses for an app with a secret. Immich's own override does it, and the file says so.

Nobody has signed in with any of them, and no container was started. The hosted services' pages carry no version, so their files have only the day.

## Build

- **One data file for an app,** with a JSON Schema: name, how it connects, address patterns with what has to be filled in, its attribute names, what our values are called on its settings page and where that page is, the plan it needs, provisioning and its habits (33), links to its own docs, when it was last checked, against which version and by which kind of check.
- **The 25 and two general ones.** The app's own documentation is the source for every value, with its address in the file. What was signed in to for real says so; what was only read says that. Never the other way round.
- **Really tried** in containers: Grafana, Gitea, Nextcloud, GitLab, Immich, Paperless-ngx, Vaultwarden, Portainer and Jellyfin behind the front check, as far as they run without a licence.
- Our own pictures or none: no logos that we have no right to.
- Docs pages are made from the same files. A dead link or a wrong shape fails CI; links are checked weekly.
- An app that needs a paid plan says so before anyone starts.

## Done when

Each of the containers above is connected by its template alone, by a script that uses only what the page says. An agent adds one through MCP by name.
