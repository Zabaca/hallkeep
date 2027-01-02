# Updating Hallkeep

For whoever runs Hallkeep: how to put a newer version in the place of the one that runs, what people notice, and how to go back. There is nothing to run beside Hallkeep itself: the newer version brings the database up to date as it starts, all of it or nothing.

**There is no way back to the older version once the newer one has started, but for a backup.** So make one first.

Nothing is released yet. Until then a version is a commit of `main`, and an update goes from one to a later one.

## Before

1. **Make a backup**, and see that it is whole: [backups](backups.md). Wait until it has ended: while something copies or tidies the whole database, the update cannot begin.
2. **Keep the version that runs now**, its image or its program, under a name of its own. You need it if you go back.
3. Read [what people notice](#what-people-notice), and the last part of this page if your version is an old one.

## One copy

Nobody can sign in from the moment in which the old one stops until the new one has started: some seconds. Whoever is in an app stays there, unless the app asks Hallkeep meanwhile, as one behind a [front check](front-check/README.md) does with each request.

With `compose.yaml`, in the folder of Hallkeep's repository. This keeps the version that runs as `hallkeep-before`, builds the newer one while the old one goes on, and then changes them:

```sh
docker tag "$(docker compose images --quiet hallkeep)" hallkeep-before
git pull
docker compose build
docker compose up --detach
```

Without Docker: build or fetch the newer program, stop the old one (Ctrl-C, or `SIGTERM`), which finishes what is under way and takes up to 25 seconds for it, and start the newer one with the same settings.

## Two copies or more behind a front

Nobody is kept from signing in, if you go in this order. The front is whatever sends each request to one of the copies.

1. Take one copy out of the front, and then stop it.
2. Start the newer version in its place. It brings the database up to date while the others go on. Wait until its log says `Hallkeep has started.`
3. Put it into the front, and [see that it goes well](#see-that-it-went-well).
4. Do the same with the next copy, until none is old.

- **One after the other.** With each copy taken out of the front before it stops, no request is cut off.
- **Do not start an older copy anew on the way.** Once the database is up to date, a version from before does not start on it (`database_schema_newer`). One that runs goes on. If one ends by itself, start the newer version in its place.
- **Older and newer copies go together for a while, and not for weeks.** It is tried from one version to the next. What is new works at the newer copies alone, so a page can be there at one press and gone at the next.
- **From a version that is much older,** stop all copies, and then start the newer ones.
- Each copy has connections to Postgres of its own: see that there is room for one copy more, if you start the new one before the old one stops. The README says how many under "Connections to Postgres".

## See that it went well

- The log says `Hallkeep has started.`, and `hallkeep ready` on its machine or in its container ends without an error. With `compose.yaml`:

  ```sh
  docker compose exec hallkeep hallkeep ready
  docker compose logs --since 10m hallkeep
  ```

- Sign in yourself, in a private window, and open an app.
- Look through the log for `WARN` and `ERROR`.

**When the newer version does not start,** it says why, and the database is as it was. Start the older one again, or leave the copies that still run. `database_locked` means that others had the tables for a whole minute: a backup that still runs, or very many people who sign in at once. Start the newer one again once that is over.

## What people notice

Measured with two copies, 100,000 entries in the audit log and more than a hundred requests a second, by `scripts/rehearse-upgrade` in Hallkeep's repository, which does the steps above while people sign in and apps ask for tokens:

- **A wait of up to a second, once.** While the tables are changed nobody is answered, and then everybody is. Where the update has to read the whole audit log, it is longer with a longer one: 1.5 seconds with 400,000 entries.
- **For some seconds before it, answers can take a tenth of a second longer,** while the newer version tries to have all tables to itself. Each time it gives way to whoever is signing in.
- Letters come as fast as before.
- Nobody is signed out.

An update from an old version can do more: [the list at the end](#updates-from-older-versions).

## Going back

**As long as an older copy still runs,** take the newer ones out of the front and stop them. The older one goes on with the newer database. So keep the last older copy until you have seen that the newer version does what you need. Do not stop it before there is a newer version that works, since it does not start again.

**When none runs any more,** the way back is the backup that you made before, and **all that came since is lost:** people who joined, and also that somebody left. Whoever was ended since then is a member again. So do this only when people cannot work with the newer version, and soon. Otherwise wait for a version in which the fault is mended, and update to that.

1. Stop every copy.
2. Restore the backup: [Restore](backups.md#restore). It keeps the newer database under another name, which knows what came since.
3. With the **older** version, which has to be the one that made the database in the backup: `hallkeep restored`, and then `hallkeep restored --yes`. Everybody signs in again.
4. Start the older version, and go through [the list for after a restore](backups.md#after-a-restore).

With `compose.yaml`, this has the older version be the one that is started. Do it between 1 and 3:

```sh
docker tag hallkeep-before hallkeep-hallkeep
```

**Why an older version refuses.** It cannot know what a newer one has changed in the tables. It might let somebody in by a rule that it does not know. One that runs already is the one before, which each newer version is tried with.

## Updates from older versions

Each of these is about old copies that run beside new ones, or about the moment in which the database is brought up to date. If you stop all copies first, none of it happens. This lists the steps that your database has:

```sh
psql --username=postgres --dbname=hallkeep --command="SELECT string_agg(version::text, ' ' ORDER BY version) FROM hallkeep._sqlx_migrations"
```

| If this one is missing | What can happen |
|---|---|
| 17 | Whoever signs in to an app behind a front check can get an error at an older copy: [the front check](front-check/README.md#while-hallkeep-is-updated) |
| 25, 36 | Somebody who signs in at that moment can be told that they have no access. Opening the app again helps |
| 43 | Letters with a code can come some 13 seconds late |
| 46 | An older copy cannot tell an app that somebody signed out, if the app was moved here and kept its own id for them, and gives it up. Move no app before all copies are new |
| 48 | An older copy counts what somebody proved by an outside login also when that login was turned off since. Turn no outside login on before all copies are new |
| 56 | Somebody who opens an app at an older copy loses what they had asked of another organization for it, a no among it. They can ask again |
| 69 | An app that asks for new tokens at that moment can be told that the sign-in has ended, and somebody who opens one that they have no access. Opening the app again helps |
| 76 | An older copy does not note which address it tells an app of somebody |
| 79 | Somebody who comes by an outside login at that moment can be told that there is none. Trying again helps |
