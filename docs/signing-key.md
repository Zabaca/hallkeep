# When the signing key does not open

Hallkeep signs what it tells apps with a signing key, which the database holds encrypted. The key ring opens it. When it does not open, nobody can sign in to an app, `/readyz` answers 503, and `hallkeep ready` says `signing_key_closed`. People still sign in to Hallkeep itself, unless something in front of it, such as a load balancer, goes by `/readyz` and sends nobody there.

Hallkeep's log says each minute which of these it is:

| Code in the log | What it is | What to do |
|---|---|---|
| `ring_key_missing` | The key was sealed with a ring key that is not in the key ring of this copy | Put that line back into the key ring, in every copy, and restart Hallkeep |
| `encrypted_value_damaged`, `signing_key_mismatch` | The row of the key was changed | Find out who can write to the database. Restore the row from a backup, or make a new key as below |
| `signing_key_unknown` | A later version of Hallkeep wrote it, or the row was changed | Run that version, or a later one. Otherwise as in the line above |

When Hallkeep does not start at all and says `key_ring_wrong`, its whole key ring is another one. Look for the copy of the right one first: with it nothing is lost.

There is no command for what follows yet. Both ways are SQL for whoever owns the tables, or for a superuser. Make a backup of the database first. With the `compose.yaml` of this repository, `docker compose exec postgres psql -U hallkeep hallkeep` opens the database.

Each organization with apps that use SAML has a key of its own for those. When that one does not open, the log says `saml_key_closed` or `saml_key_unfit` with the id of the organization, and nobody there can sign in to an app with SAML. `hallkeep saml show` says so too. The same two causes in the table are to be looked at first, a ring key that is missing and a row that was changed: with the right ring key everything goes on as it was.

## A new signing key

**What stops:** whatever Hallkeep has signed for apps so far is not taken any more. People may have to sign in to their apps again. Those who are signed in to Hallkeep stay so.

```sql
BEGIN;
SELECT set_config('hallkeep.system', 'signing', true);
DELETE FROM hallkeep.signing_keys;
COMMIT;
```

Restart every copy of Hallkeep. It makes a new key as it starts. Apps that keep a copy of the public keys fetch the new one when they meet it, or when they are restarted.

## The whole key ring is lost for good

**What stops:** all of the above, and everything else that was encrypted with it stays closed: a password of a mail server has to be entered again, and letters that were waiting are not sent.

```sql
BEGIN;
SELECT set_config('hallkeep.system', 'signing', true);
DELETE FROM hallkeep.signing_keys;
DELETE FROM hallkeep.key_ring_checks;
COMMIT;
```

Then make a new key ring with `hallkeep key-ring new <file>`, give it to every copy, and start them. Copy it to a safe place that is not the database or its backups.

**Organizations with apps that use SAML** each need another key for those, and until every app has its certificate nobody signs in to that app:

1. `hallkeep saml show` lists the keys. If there is one beside the one that signs, end it first: `hallkeep saml end-key <id>`.
2. `hallkeep saml new-key` makes the next one and prints its certificate. Give that to each app.
3. `hallkeep saml sign-with <id>` goes over to it, and `hallkeep saml end-key <id>` ends the one that does not open.

The audit log says that a new signing key was added. It does not say that the old ones were taken out, so write that down where you keep such things.

## After a backup was restored: the key for SAML

This is for organizations with apps that use SAML. Each organization signs for those with a key of its own, which is in the database too. If it went over to another key after the backup was made, **the key from before signs again**. Neither Hallkeep's pages nor its audit log can know that, since both come from the backup.

- Apps that have only the newer certificate let nobody in.
- If the key from before was stolen, whoever has it can sign in as anybody at each app that still has its certificate, as if it had never been ended.

So compare the certificate that signs with the one that the apps have. If they are not the same, make another key ready, add its certificate at each app and go over to it. Then end the key from before **again**, at once if it was stolen, and take its certificate out of every app.
