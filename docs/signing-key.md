# When the signing key does not open

Hallkeep signs what it tells apps with a signing key, which the database holds encrypted. The key ring opens it. When it does not open, nobody can sign in to an app, `/readyz` answers 503, and `hallkeep ready` says `signing_key_closed`. People still sign in to Hallkeep itself, unless something in front of it, such as a load balancer, goes by `/readyz` and sends nobody there.

Hallkeep's log says each minute which of these it is:

| Code in the log | What it is | What to do |
|---|---|---|
| `ring_key_missing` | The key was sealed with a ring key that is not in the key ring of this copy | Put that line back into the key ring, in every copy, and restart Hallkeep |
| `encrypted_value_damaged`, `signing_key_mismatch` | The row of the key was changed | Find out who can write to the database. Restore the row from a backup, or make a new key as below |
| `signing_key_unknown` | A later version of Hallkeep wrote it, or the row was changed | Run that version, or a later one. Otherwise as in the line above |

When Hallkeep does not start at all and says `key_ring_wrong`, its whole key ring is another one. Look for the copy of the right one first: with it nothing is lost.

For the two cases below there is a command each. Without `--yes` a command only looks: it says what would stop, and changes nothing. Both read the address of the database and the key ring where `hallkeep serve` does, from `HALLKEEP_DATABASE_URL` and `HALLKEEP_KEY_RING_FILE` or `HALLKEEP_KEY_RING`. They ask nobody who they are, since whoever has those two can read and change everything in the database without them. With the `compose.yaml` of this repository they run as `docker compose run --rm hallkeep key-ring lost`, and so on.

Each organization with apps that use SAML has a key of its own for those. When that one does not open, the log says `saml_key_closed` or `saml_key_unfit` with the id of the organization, and nobody there can sign in to an app with SAML. `hallkeep saml show` says so too. The same two causes in the table are to be looked at first, a ring key that is missing and a row that was changed: with the right ring key everything goes on as it was.

## A new signing key

This is for a key ring that is the right one and a signing key that does not open all the same, since its row was changed.

**What stops:** whatever Hallkeep has signed for apps so far is not taken any more. People may have to sign in to their apps again. Those who are signed in to Hallkeep stay so.

```sh
hallkeep signing-key new
```

Make a backup of the database, and then say yes:

```sh
hallkeep signing-key new --yes
```

Restart every copy of Hallkeep. It makes a new key as it starts. Apps that keep a copy of the public keys fetch the new one when they meet it, or when they are restarted.

A signing key that opens is never taken out, so a copy of Hallkeep may be at work meanwhile.

## Ring keys that are lost for good

This is for when the whole key ring is gone, and for when one line of it is. What was sealed with a ring key that you still have stays as it is.

**What stops:** all of the above, and everything else that was sealed with what is lost. The command counts it and says for each what makes it go again:

- Authenticator apps of people. Nobody is let in with a password alone instead: they use a passkey or a recovery code, or an admin starts a recovery.
- Passwords of mail servers, tokens with which Hallkeep looks after the accounts in an app, and the secrets of outside logins. An admin enters each again. Until an app has its token again nobody is closed out of it, which Home and the reports on leaving say.
- Letters that were waiting, codes that were just sent, and requests of agents that waited for a yes. They are begun again.
- The keys for SAML, one for each organization with such apps. Nobody signs in to those apps until each has the new certificate.

1. **If a copy of Hallkeep still runs, do not stop it yet.** It has the right key ring, or it would not have started. Get it out of there first: see "The key ring of a copy that runs" below. With it nothing is lost.

   Only when it is in no copy, stop them all (`docker compose stop hallkeep`), and whatever keeps connections to the database open for them, such as a connection pooler. While anything is connected that could change the database the command refuses, and says what it is, from where and since when. A monitor or a backup that only reads is not in the way. Give the command the database's own address, not that of a connection pooler: behind one that gives its connections a name of its own it is refused with `database_through_pooler`. Others, such as PgBouncer, can hide a copy that runs without the command noticing.

   **Stop every one, also one that has lost the database.** The command does not see a copy without a connection, and that one has the old key ring in its memory. When it finds the database again, it seals with the old one, and the other copies cannot open that. If one was forgotten, stop it and give `hallkeep key-ring lost` again, which finds what it sealed.

   Then make a backup of the database.

2. If the whole key ring is gone, make a new one. If you have part of it, use that.

   ```sh
   hallkeep key-ring new <file>
   ```

   With `compose.yaml` this is done already: `docker compose up` makes one wherever there is none.

3. Look, with the key ring that is to be used from now on. **If it says that nothing in the database opens, it cannot know whether the right key ring is lost or you gave it the wrong one.** It names the ring keys that are missing. Search your backups and your other machines for a line that begins with `hk_ring_` and that name.

   ```sh
   hallkeep key-ring lost --key-ring-file <file>
   ```

4. Only when they are nowhere, name them and say yes:

   ```sh
   hallkeep key-ring lost <ring key> --yes --key-ring-file <file>
   ```

   The look ends with this command as it has to be given. All of it is done at once or nothing is. If it is interrupted, give it again.

5. Copy the key ring to a safe place that is not the database or its backups. Give it to every copy of Hallkeep, and start them.

6. Give each app that uses SAML its new certificate. The command named the organizations and the apps. The certificate is in the console under Settings, "The certificate that apps trust", and `hallkeep saml show` prints it.

Codes that are over and letters that were sent are not touched: Hallkeep never opens them again, and removes them by itself.

With `--json` both commands give what they found as fields, also when they only looked. Without `--yes` they then end with the exit code 2.

The audit log says which ring keys were given up and how much of what was lost. The log of each organization says what was lost there.

If a ring key turns up later, what was sealed with it is gone from the database all the same. Only the backup from step 1 has it.

## The key ring of a copy that runs

How to get it depends on how the copy was given it. What these print is the key ring itself, so do it where nobody looks on, and write it to a file that only you can read.

- **With `HALLKEEP_KEY_RING_FILE`:** copy the file that this names, on the machine where the copy runs. From a container: `docker compose cp hallkeep:/var/lib/hallkeep/key-ring <file>`.
- **With `HALLKEEP_KEY_RING`:** it is in the environment that the copy was started with. Of a container, `docker inspect --format '{{json .Config.Env}}' <container>` prints that, with `\n` between the lines of the key ring. On a Linux machine, `tr '\0' '\n' </proc/<process id>/environ` does, for root and for whoever the copy runs as. The settings that it was started from may have it too, such as a secret of Kubernetes or a file of systemd.

Then look with it: `hallkeep key-ring lost --key-ring-file <file>` says "No ring key is missing" when it is the right one.

If the file is gone from a copy that still runs, Hallkeep has no way to give the key ring out. People can still sign in there, so there is time to search the backups of that machine before you stop it.

## A key for SAML that does not open

This is for one organization whose key was changed in the database, with a key ring that is the right one. The commands above leave such a key as it is. Until every app has the new certificate, nobody signs in to that app:

1. `hallkeep saml show` lists the keys. If there is one beside the one that signs, end it first: `hallkeep saml end-key <id>`. When that is refused since the key still signs for some apps, say `hallkeep saml sign-with <id of the one that signs>` before it: then none stays with the old one.
2. `hallkeep saml new-key` makes the next one and prints its certificate. Give that to each app.
3. `hallkeep saml sign-with <id>` goes over to it, and `hallkeep saml end-key <id>` ends the one that does not open.

The console does these three with one button: Settings, "The certificate that apps trust". It says first which apps let nobody in until they have the new one.

## A newer ring key, while people sign in

With several copies of Hallkeep and something in front of them, such as a load balancer, nobody notices it. That is so only if each copy is restarted like this, one after the other:

- **Take it out of the front first,** and then stop it. From the moment that it is told to stop it finishes what it has begun and takes no new connection. Or have the front try another copy when one refuses the connection. Without either, somebody gets an error.
- **Wait until it is ready** before it goes back into the front, and before the next one is stopped: `/readyz` answers 200, and `hallkeep ready` says so on its machine.

Then:

1. Make a newer ring key with `hallkeep key-ring new <new file>`, and take its line.
2. Add the line **above the last one** in the key ring of every copy, and restart them. They all open with it now, and none seals with it yet.
3. Look whether every copy has it. As it starts, each logs the names of its ring keys, the last one last: `These ring keys are in the key ring, and the last one seals.` A name is the 16 letters and digits after `hk_ring_` in the line, and no secret. Nothing else tells of a copy that was forgotten, until people get errors there.
4. Move the line to the end in every copy, and restart them in the same way. From then on it seals.

If it is put at the end at once, a copy that has not restarted cannot open what the others seal, and people who sign in there get an error. With one copy, put it at the end and restart.

Keep every older line. What was sealed with it stays sealed with it, and Hallkeep does not start without it.

Once the newer one is last, two things begin anew. What an agent has asked for and a person has not answered yet can be asked for a second time, so that two requests wait. And the letters that an app may send to one address are counted from nothing.

The signing keys need nothing: Hallkeep makes a new one every three months and publishes it a week before it signs.

## After a backup was restored: the key for SAML

This is for organizations with apps that use SAML. Each organization signs for those with a key of its own, which is in the database too. If it went over to another key after the backup was made, **the key from before signs again**. Neither Hallkeep's pages nor its audit log can know that, since both come from the backup.

- Apps that have only the newer certificate let nobody in.
- If the key from before was stolen, whoever has it can sign in as anybody at each app that still has its certificate, as if it had never been ended.

So compare the certificate that signs with the one that the apps have. If they are not the same, make another key ready, add its certificate at each app and go over to it. Then end the key from before **again**, at once if it was stolen, and take its certificate out of every app.

The same is true of each app that went over by itself: after the backup it is answered with the key that it had then. `hallkeep saml show` names those that stay with the key from before.

## Another key for SAML, app by app

Most apps hold one certificate. If all go over at the same moment, nobody gets in to any of them until somebody has been in the settings of each. So each can go over by itself:

1. `hallkeep saml new-key` makes the next key and prints its certificate.
2. `hallkeep saml sign-with <id> --apps-stay` begins with it. Apps that are added from now on get it. Those that are there are answered with the key from before, so nothing changes for them, except for an app that keeps only the last certificate of our metadata (below).
3. For each app: put the new certificate into it, and at once say `hallkeep saml sign-with <id> --app <app>`. An app that holds both can have it long before. Sign in to it. If it lets nobody in, `hallkeep saml sign-with <id of the key from before> --app <app>` goes back, for this app alone.
4. `hallkeep saml show` names the apps that stay with the key from before. When none is left, take the old certificate out of each app that has both, and end the key: `hallkeep saml end-key <id>`. Before that it is refused.

While apps stay with the key from before, the metadata names both certificates, and the one from before is first. An app that reads the metadata by itself and takes every certificate in it needs nothing in step 3 but the command. One that takes only the first keeps working until it goes over, so do that one last, and give it the certificate by hand.

**One that takes only the last lets nobody in as soon as it reads the metadata again,** from step 1 on, since the new certificate is the last. passport-saml-metadata 5.0.0 for Node does that as it comes. Send such an app over first, right after step 1: `hallkeep saml sign-with <id> --app <app>`. Or have it take all: `multipleCerts: true` in that library.

The console does all of this too: Settings, "The certificate that apps trust".

**When somebody else may have the key, do not go app by app.** Say `hallkeep saml sign-with <id>` with neither option, and then `hallkeep saml end-key <id of the key from before>`. Nobody gets in to an app until it has the new certificate. Ending the key here is not enough: whoever has it can sign in as anybody at each app that still trusts its certificate, so take that out of every app first of all.
