# Grafana behind Hallkeep

People sign in to Grafana with their passkey, and Hallkeep says who may open it and who is an admin there. You need Docker and `jq`, and a browser on the same machine.

This goes on with the Hallkeep that `docker compose up` starts in the folder of the whole project, with what is in it. If you have none yet, the first line starts it, and the second shows the link to set it up with. All of these are for this folder:

```sh
docker compose up --detach --wait
docker compose logs hallkeep
./add-grafana you@example.com       # the address that you gave when you set Hallkeep up
```

Then open http://localhost:3000. If that port is taken, set `GRAFANA_PORT` before the first line, and keep it set. The same goes for `HALLKEEP_PORT`, which has to be what it was when Hallkeep was set up.

[`compose.yaml`](compose.yaml) has every setting that Grafana needs, and [`add-grafana`](add-grafana) every command that Hallkeep needs. To try more of them:

```sh
alias hallkeep='docker compose exec -e HALLKEEP_KEY hallkeep hallkeep'
hallkeep key create --owner
read -rs HALLKEEP_KEY && export HALLKEEP_KEY    # paste the key here, and press Enter
hallkeep group remove-member grafana-admins --person you@example.com   # no longer opens Grafana
hallkeep audit
```

Someone who has access to Grafana without being in that group is a viewer there. Grafana lets nobody sign in who would stop being its last admin that way.

Grafana takes nobody without an email address, and Hallkeep tells apps only an address that is known to be the person's. That takes a letter or a code that is sent to it, or your word: `add-grafana` runs `hallkeep vouch` for the address you give it, and the audit log says so. This Hallkeep has no mail server, so to let a colleague in, pass their link on by hand and vouch for them once they have joined:

```sh
hallkeep person invite sam@example.com --group grafana-admins   # prints a link for them
hallkeep vouch sam@example.com         # says whose address it would be
hallkeep vouch sam@example.com --yes
```

With a mail server, which the settings of `HALLKEEP_MAIL_HOST` and beside it in `../../compose.yaml` name, the letter shows whose the address is, and nobody has to vouch.

Grafana keeps the people it has seen by their address too. When an address goes over to somebody new, such as reception@example.com, Hallkeep tells Grafana that it is another person, and Grafana refuses them because somebody with that address exists already. Remove the old one in Grafana first, or give them another address there, under Administration, Users.

Vouch only for an address of which you know that it is theirs: it counts in every app. `--take-back` takes your word back.

Grafana asks Hallkeep again when someone does something there and it last asked five minutes ago or longer. Whoever has lost their access by then, or has signed out of Hallkeep, is signed out of Grafana too. What they are there, an admin or a viewer, changes only when they sign in again.

## When the secret is lost

`add-grafana` adds Grafana once, and Hallkeep tells its secret only then. It is in `.env.grafana` beside this. If that file is lost, make another secret, which ends the one before. With the alias and the key from above:

```sh
hallkeep app new-secret grafana
```

Write what it prints into `.env.grafana`, and start Grafana with it by `docker compose up --detach grafana`:

```sh
GF_AUTH_GENERIC_OAUTH_CLIENT_ID=...
GF_AUTH_GENERIC_OAUTH_CLIENT_SECRET=...
```

## Throwing it away

`docker compose --profile grafana down --volumes` throws all of it away, Hallkeep and its key ring too.
