# Grafana behind Hallkeep

People sign in to Grafana with their passkey, and Hallkeep says who may open it and who is an admin there. You need Docker and `jq`, and a browser on the same machine.

```sh
docker compose up --detach
docker compose logs hallkeep        # the link to set Hallkeep up with
./add-grafana you@example.com       # the address that you gave when you set it up
```

Then open http://localhost:3000. If one of the ports is taken, set `HALLKEEP_PORT` or `GRAFANA_PORT` before the first line, and keep them set.

[`compose.yaml`](compose.yaml) has every setting that Grafana needs, and [`add-grafana`](add-grafana) every command that Hallkeep needs. To try more of them, from this folder:

```sh
alias hallkeep='docker compose exec -e HALLKEEP_KEY -e HALLKEEP_SERVER=http://localhost:8080 hallkeep hallkeep'
hallkeep key create --owner
export HALLKEEP_KEY=hk_key_...
hallkeep group remove-member grafana-admins --person you@example.com   # no longer opens Grafana
hallkeep audit
```

Someone who has access to Grafana without being in that group is a viewer there. Grafana lets nobody sign in who would stop being its last admin that way.

Grafana keeps its own session once someone is in, so what changes in Hallkeep counts from their next sign-in there.

`docker compose --profile grafana down --volumes` throws all of it away.
