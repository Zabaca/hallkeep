# Backups, and what comes after a restore

Hallkeep keeps everything in one Postgres database, and the secret that opens what is encrypted there in a file, the key ring. This page is for whoever runs it: how to make a backup, how to see that it is whole, and what to do on the day that you need it. All of it is done with Postgres's own commands, and one of Hallkeep's.

A restored database is as it was when the backup was made. It knows nothing of what happened since: who left, which key was ended, which link was used. So **never start Hallkeep on a restored database before you have run `hallkeep restored`**. Nothing else says that it was forgotten: old sessions and keys work again, also those of whoever has left since, and the audit log is silent. If Hallkeep was started too early, stop it and run the command now. It still ends all of it.

`scripts/rehearse-loss` in Hallkeep's repository does all that is below against a real Postgres, with the commands of this page.

## Make the role that copies

Hallkeep's own login cannot make a backup. Every table lets it see one organization at a time, so `pg_dump` stops with `query would be affected by row-level security policy`. **Do not give it `--enable-row-security`** to get past that: it then ends well, and the file has all tables and none of the rows.

Make a role that only reads, and sees everything. Start Hallkeep once in this version before, or run `hallkeep migrate` as the owner of the schema if Hallkeep's login is another: that takes from everybody else the functions that write with its own rights. Then, as a superuser of Postgres:

```sql
CREATE ROLE hallkeep_backup LOGIN BYPASSRLS;
GRANT pg_read_all_data TO hallkeep_backup;
```

Give it a password of its own with `\password hallkeep_backup` in `psql`, and keep that where the backup is made and nowhere near Hallkeep. Whoever has it can read every organization. Hallkeep refuses to start with it: `database_role_skips_walls`.

It reads the passwords of Postgres itself as well, as hashes: those of every login on the server (`pg_authid`). If other databases are on the same server, it reads those too. `REVOKE CONNECT ON DATABASE other FROM PUBLIC;` keeps it out of one.

## Make a backup

```sh
pg_dump --dbname=postgres://hallkeep_backup@localhost/hallkeep --format=custom >hallkeep.dump
```

Hallkeep goes on meanwhile. Look at the exit code: when it is not 0, there is no backup. Do it as often as you can bear to lose what came after it, and give each file its time in the name. Keep several, on another machine than the database. A backup has names, addresses, and the hashes of passwords: keep it as safe as the database.

With `compose.yaml`, put `docker compose exec -T postgres` before each Postgres command on this page, and `hallkeep` in the place of the login `postgres`. That login is the superuser there.

**To lose less than that,** Postgres can send away all that it writes as it writes it, and be brought back to any moment: [continuous archiving](https://www.postgresql.org/docs/18/continuous-archiving.html). It copies the whole server and not one database. What you do after such a restore is the same.

## Keep the key ring somewhere else

The backup does not have the key ring. That is on purpose: whoever finds the backup alone cannot open what is encrypted in it. So copy the key ring file once, and again each time you add a key to it, to a place that is not where the backups are. Take no line out of it as long as you keep a backup from a time when that line was in use.

Without the key ring a restored Hallkeep does not start. [When the key ring is lost for good](signing-key.md#the-whole-key-ring-is-lost-for-good) says how to go on, and what has to be given anew.

## See that a backup is whole

Restore it beside the real one, under another name, and look. **Never start Hallkeep on it:** it would send the letters that waited, and change accounts in your apps.

```sh
createdb --username=postgres hallkeep_check
pg_restore --username=postgres --dbname=hallkeep_check --no-owner --no-acl --exit-on-error --single-transaction <hallkeep.dump
psql --username=postgres --dbname=hallkeep_check --command="SELECT (SELECT count(*) FROM hallkeep.organizations) AS organizations, (SELECT count(*) FROM hallkeep.people) AS people, (SELECT max(at) FROM hallkeep.audit_log) AS newest"
dropdb --username=postgres hallkeep_check
```

`organizations` has to be the number that you know. `people` is at least as many as there are members, since whoever has left is counted too. `newest` is the last thing that happened before the backup was made, which can be a while ago where little happens. **If they are 0 and `newest` is empty, the file has the tables and none of the rows,** though every command ended well: it was made by the wrong role, with `--enable-row-security`. Do this on a fixed day, and not for the first time when you need it.

## Restore

1. **Stop every Hallkeep** that uses the database.
2. If there is still a database, keep it. It can know what the backup does not. This gives it another name:

   ```sh
   psql --username=postgres --dbname=postgres --command="ALTER DATABASE hallkeep RENAME TO hallkeep_lost"
   ```

3. On a new server, make Hallkeep's login first: `psql --username=postgres --command="CREATE ROLE hallkeep LOGIN CREATEROLE"`, and then `\password hallkeep` in `psql`, with the password from your `HALLKEEP_DATABASE_URL`. With `compose.yaml` there is nothing to make. Then restore as that login, so that all of it is Hallkeep's own:

   ```sh
   createdb --username=postgres --owner=hallkeep hallkeep
   pg_restore --dbname=postgres://hallkeep@localhost/hallkeep --no-owner --no-acl --exit-on-error --single-transaction <hallkeep.dump
   ```

   It is all restored or nothing. What it says about rights that are missing needs nothing: Hallkeep gives them again.

4. Put the key ring back, if that was lost too.

## Say that it was restored

With the same `HALLKEEP_DATABASE_URL` as Hallkeep has, and while it is stopped:

```sh
hallkeep restored
```

It says what would end, what it cannot know, and changes nothing. Read it. Then:

```sh
hallkeep restored --yes
```

Now this has ended, all of it or nothing, and the audit log of each organization says so:

- every session and every sign-in to an app, with its codes and refresh tokens. Apps that listen for sign-outs are told,
- every code and link that was sent by mail, every recovery code, and sign-ins that were under way,
- every key of an agent, and every program that acts for somebody,
- every open invitation, and every approval that waited,
- plans and previews that nobody had applied, letters that waited, and all that Hallkeep was about to do in the accounts of apps,
- Hallkeep's signing keys. It makes a new one as it starts. An app that keeps the old one for long may have to be started again.

The command is refused with `database_in_use` while a Hallkeep may still run on the database, and says who is connected: the role, the program, from where and since when. What counts is a role that may change Hallkeep's tables. A monitor or a backup that can only read is in the way only while it reads, and your own `psql` only while it has a transaction open. Whoever connects while the command works waits until all has ended. Whoever holds a table that the command writes is named as well, also a `psql`.

Give the command the database's own address, not that of a connection pooler. One that gives its connections a name of its own hides who is connected, and the command is refused with `database_through_pooler`. Others, such as PgBouncer, can hide a copy that runs without the command noticing.

**Still stop every Hallkeep first.** One that runs on without a connection is not seen by the command, and has the old signing key in its memory. When it finds the database again, its old sessions and keys are refused, but it signs new tokens with the old key and publishes that, until it reads the keys again: up to an hour. If one was forgotten, stop it now and start it anew.

If you restore once more, run the command once more. A second run changes nothing as long as Hallkeep was not started in between. After that it ends all that came since, new sign-ins and new keys too: look without `--yes` first.

With `compose.yaml`: `docker compose stop hallkeep`, and then `docker compose run --rm hallkeep restored`.

### An organization that Hallkeep would remove

Hallkeep removes what an ended organization had 30 days after its end, and it does so right after it starts. If the command says that this is due for one, and that organization was brought back after the backup was made, run this first, as a superuser, with its short name in the place of `SHORT-NAME`. It sets the end to now:

```sql
BEGIN;
SET LOCAL session_replication_role = replica;
UPDATE hallkeep.apps a SET disabled_at = now()
  FROM hallkeep.organizations o JOIN hallkeep.organization_ends e ON e.organization_id = o.id
  WHERE o.name = 'SHORT-NAME' AND a.organization_id = o.id AND a.disabled_at = e.ended_at AND e.taken_back_at IS NULL;
UPDATE hallkeep.organization_ends e SET ended_at = now()
  FROM hallkeep.organizations o
  WHERE o.name = 'SHORT-NAME' AND e.organization_id = o.id AND e.taken_back_at IS NULL;
COMMIT;
```

Then `hallkeep end-organization SHORT-NAME --take-back` brings it back.

## After a restore

Start Hallkeep where only you reach it: leave the proxy in front closed to everybody else. `hallkeep key create --owner` makes a key for what is below. Where there are several organizations, make one for each, with `--organization` and its short name. Then go through this list, and only then let people in.

Home in the console has this list too, in short and with links, for whoever may read the audit log. So has the API: `GET /api/v1/organizations/{organization}/restore`. It stays there until an owner says that all of it was looked at, but no longer than the audit log keeps the restore: 365 days, or what the organization has set, which can be 30. With a short one, go through it before that.

Hallkeep cannot know what happened after the backup was made, and does not guess. What does know: people; the database that was lost, if you still have it; letters that were sent; and a copy of the audit log, if you keep one.

The lost database says what happened since in its audit log. Put the time that `hallkeep restored` said in the place of `TIME`:

```sh
psql --username=postgres --dbname=hallkeep_lost --command="SELECT l.at, o.name AS organization, l.kind, l.actor_name, l.details FROM hallkeep.audit_log l LEFT JOIN hallkeep.organizations o ON o.id = l.organization_id WHERE l.at > 'TIME' AND l.kind NOT IN ('session_started', 'session_ended', 'app_opened') ORDER BY l.at"
```

| What can be back | How to look, and what to do |
|---|---|
| Somebody who left since | Ask whoever lets people go. `hallkeep person list` and `hallkeep person end`. Do this first. |
| Somebody whose date of leaving was moved or taken back since | Their access ended when Hallkeep started. An admin invites them again. |
| A role, a group or access that was taken away since | `hallkeep person show`, `hallkeep group list`, `hallkeep access list`. If the organization is kept in a file, `hallkeep plan` shows every difference. |
| A passkey, a second step or a password that was removed or changed since, as after a theft | Hallkeep cannot tell which. Whoever lost a device or changed a password since takes it off again, on the page about how they sign in. Ask everybody, and owners first. |
| Sign-in rules from before | `hallkeep rules show`. |
| The certificate and the key that sign for apps with SAML | The command says the fingerprint. If it was replaced since, apps let nobody in, and a stolen key is good again: [the key for SAML](signing-key.md#after-a-backup-was-restored-the-key-for-saml). |
| Who has which name or address at an app with SAML | The app knows a person by it, and Hallkeep has forgotten what it told the app since. A name or an address that went to somebody else is the first person's again, and one that was new is free. Before anybody gets one that is not theirs already, look in the app whose account it is: whoever comes under it gets into that. The command names the apps. |
| An app's secret, a proxy's key, a token for provisioning that was replaced since | The app has the new one and Hallkeep the old one, so it does not get in. Make a new one, above all where the old one was stolen. |
| An outside login, its secret or its certificate that was changed or turned off since | `hallkeep outside-login list`. |
| An address or a name that was taken out since | `hallkeep remove-name` again, for whoever asked for it. The backup itself has it until you delete that. |
| An app that was offered, or a domain whose people join by themselves, since taken back | `hallkeep offer list`, and the page of the organization's domains. |
| Accounts in apps | Hallkeep does nothing there until somebody has read a new preview and said yes: `hallkeep provisioning preview`. Somebody who left since is in it as an account to be made or opened, if they are not ended here first. |
| Invitations that were used since | Whoever joined since is not here. Invite them again. An app may take them for somebody new. |
| Keys of agents | Each needs a new one: `hallkeep key create`. |

Apps have sessions of their own. Those that do not listen for sign-outs keep people in until they end that themselves.

What was counted to hold back whoever tries too often is as it was in the backup.

## Keep the audit log elsewhere too

Hallkeep does not send its audit log anywhere by itself today. An auditor, or an agent with that role, can take it out as a file:

```sh
hallkeep audit --export "audit-log-$(date +%Y-%m-%d-%H%M).jsonl"
```

It writes over no file that is there, so the time is in the name. A key reads the log of its own organization: where there are several, take it out with a key for each.

Do that more often than the backup, and keep the files where whoever runs the database cannot change them. After a restore, the entries in them that are newer than the backup are the list of what was lost: who left, which role was taken, which key was ended. Without them nobody can say what is missing.

## Other bad days

`scripts/rehearse-loss` goes through these too.

- **A Hallkeep is killed as it writes.** Each change is saved whole, with its entry in the audit log, or not at all. Whoever had no answer looks whether it was done. Other copies of Hallkeep go on.
- **The disk of Postgres is full.** Hallkeep answers changes with `database_unavailable`, and its log says that the disk is full. Nothing is done by halves. Once there is room it goes on by itself. Watch the disk, above all with continuous archiving, which keeps files until they have been sent away.
- **A clock is wrong by minutes.** People still get into Hallkeep. Apps are where it shows: when Hallkeep's clock is five minutes behind, its tokens have run out before an app reads them, and when it is ahead, many apps refuse them as being from the future. Codes from an authenticator app are refused either way. Have the machine set its clock by the network.
