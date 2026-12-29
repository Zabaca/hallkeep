# For an agent: add sign-in with Hallkeep to an app

You are to add sign-in to a TypeScript or JavaScript app that has a server. Read this page to its end before you change anything, then [the README of the library](../../packages/js/README.md) (`packages/js/README.md`), which has every function and its rules. When you want to see a whole app, read [`examples/app/app.ts`](../../examples/app/app.ts) and `notes.ts` beside it.

Stop and say so when the app is only code in a browser, or stands under a path such as `https://example.com/tasks`: the library is not for those yet.

## 1. Find out

Read the app first: every address that it answers, where it keeps data, what reads a request's body, how its tests start it. Then ask your person, once and together, only for what you could not find:

| Ask | When nobody can say |
|---|---|
| The address of the Hallkeep, and a key: `HALLKEEP_SERVER` and `HALLKEEP_KEY` | You cannot go on. `hallkeep whoami` says whether they work |
| Do only your colleagues use the app, or several customers? | Only colleagues, but keep the data by organization all the same |
| What may somebody do who has no role, and what takes one? | Everybody who has the app reads. Changing anything takes the role `editor` |
| Whose is the data that is there already? | The organization that `hallkeep organization show` names. Say that you did so |

`hallkeep` is one program. Where it is not on the path, ask for it, or build it in the repository of Hallkeep with `cargo build` (`target/debug/hallkeep`).

## 2. Add the app to Hallkeep

Give every address now. Once somebody has access, another one waits for a person.

```sh
umask 077
hallkeep app add tasks-dev --title "Tasks (dev)" \
  --redirect http://localhost:3000/auth/callback \
  --logout http://localhost:3000/ \
  --tell-sign-out http://localhost:3000/auth/backchannel \
  --offline-access --json > hallkeep-app.json
```

The secret is in that file and is never shown again. Do not print it. Put it where the app reads its settings, and make sure that git leaves both files out before you write them:

```sh
jq -r '"HALLKEEP_ISSUER=\(.settings.issuer)\nHALLKEEP_CLIENT_ID=\(.settings.client_id)\nHALLKEEP_CLIENT_SECRET=\(.settings.client_secret)"' hallkeep-app.json >> .env
echo "HALLKEEP_SECRET=$(openssl rand -base64 32)" >> .env
rm hallkeep-app.json
```

Then the roles, and who has access. Nobody has, not even an owner:

```sh
hallkeep app-role add tasks-dev editor --title Editor
hallkeep access grant --app tasks-dev --person robin@example.com --role editor
```

**Exit code 9 means that a person has to say yes.** Nothing was done, and a link was printed. Give it to your person, and do not send the command again: Hallkeep does it when they have said yes. `hallkeep approval show <id>` says what has become of it. Do not look for another way to the same thing.

## 3. Change the app

In this order. Each step leaves an app that runs.

1. **Make `hallkeep` once,** in a file of its own, from the settings. A setting that is missing stops the app at the start.
2. **`handle` before everything,** also before whatever reads a request's body: Hallkeep tells of a sign-out in one. The README has it for Bun, Node, Express and Workers.
3. **Give all data an organization.** A column `organization_id` in every table that people see something of, filled for what is there, and never empty. Then **the organization is the first argument of every function that reads or writes,** and stands in every `WHERE`, also where there is an id: `WHERE organization_id = ? AND id = ?`. Do it so that a call without it does not compile.
4. **Ask for the session at every address,** and refuse without it. Go through the list of step 1 and leave none out: pages, forms, what scripts fetch, files, sockets.

   ```ts
   const session = await hallkeep.session(request, { organization });
   ```

   - Only colleagues: `organization` is the id from `hallkeep organization show`, in a setting of the app.
   - Several customers: it is in the address, `/o/<id>/tasks` and `/api/o/<id>/tasks`. The front page leads whoever is signed in to `/o/${session.organization.id}/tasks`.

   Without a session a page leads to `hallkeep.signInPath(path, { organization })`, and what a script fetches gets 401.
5. **From there on use `session.organization.id`,** and not the address, the body or a header.
6. **Look at the role in each address that changes something:** `session.hasRole("editor")`, else 403. Before what cannot be undone, such as deleting, take `refresh` in the place of `session`. Hide the button as well, for whoever reads only.
7. **Turn away what another host sends:** whatever is not `GET` or `HEAD` and has a `Sec-Fetch-Site` other than `same-origin` gets 403.
8. **Who did it** is `session.person.sub`, with `session.person.name` to show. Take away any field where people typed who they are.
9. **Catch `HallkeepError`** around all of it: `hallkeep.problem(error, request)` for a page, `error.response()` for a script or an API. Do not turn it into "not signed in": somebody who is at another customer in this browser, or whose Hallkeep does not answer, is signed in.
10. **Signing out** is a form that sends a `POST` to `hallkeep.signOutPath`. With several customers there is one more, to `hallkeep.switchPath`.

Never:

- find or join anybody's data by `email`, `name` or `sub` alone, or by the `title` or `name` of an organization
- take the organization or a role from a header, a cookie of your own, or what the browser sent, without the session asked for at that one
- write a session, an access token or a role into a page, a log or your own database. `hallkeep.forBrowser(session)` is what a page may have
- write anything of the protocol yourself, or turn off a check to get past an error

## 4. Try it

**Without a person.** Give the app a stand-in in its own tests, so that they need no Hallkeep. `hallkeep` is what you made in step 3, and nothing is asked when it is made:

```ts
function signedIn(id: string, roles: string[]): typeof hallkeep {
  const session = async (_request: Request, at?: { organization?: string }) => {
    if (at?.organization !== id) throw new HallkeepError("organization", "Another organization.", { organization: at?.organization ?? "" });
    return {
      person: { sub: "person-1", name: "Ana Duarte" },
      organization: { id, name: "lakeside-bakery", title: "Lakeside <Bakery>" },
      roles,
      hasRole: (role: string) => roles.includes(role),
      accessToken: "",
      expiresAt: new Date(Date.now() + 300_000),
    };
  };
  return { ...hallkeep, session, refresh: session } as typeof hallkeep;
}
```

Write these tests, and see each go red when you take out the line that it is for:

- [ ] Nobody signed in: every address of your list leads to signing in or gives 401, and none gives data.
- [ ] The same person at two organizations: what is kept at one is not in any list of the other, and its id gives 404 there, for reading, changing and deleting.
- [ ] Signed in at one organization, with an address of the other: 409, and nothing is changed.
- [ ] Somebody without the role: 403 at every address that changes something, also without the button.
- [ ] A `POST` with `Sec-Fetch-Site: same-site`: 403.
- [ ] The data from before belongs to the organization that you were told, after the change ran on a copy of it.

**With the real Hallkeep,** still without a person:

```sh
curl -si http://localhost:3000/ | head -1                      # no data in it
curl -si http://localhost:3000/auth/sign-in | grep -i '^location'   # leads to your Hallkeep
curl -sL -c jar -b jar http://localhost:3000/auth/sign-in | grep -i '<title>'; rm jar
```

The last one says `Sign in to Tasks (dev)`. When it says `This app cannot sign you in yet`, an address or a setting is not as Hallkeep has it: `hallkeep app show tasks-dev`.

**With a person.** You cannot sign in for them: it takes their passkey. Ask them to open the app in Chrome or Firefox, sign in, change something and sign out. Then `hallkeep app show tasks-dev --json` has `"ever_worked": true` under `sign_ins`. When it did not work, ask for the reference on the page: `hallkeep explain <reference>` says why, and what mends it.

## 5. Say what you did

- What of the app now takes signing in, which role does what, and whose the old data is.
- What you decided because nobody said.
- What you tried, what only a person can try, and what you did not try.
- What is left for the real place: an app of its own in Hallkeep with its `https` addresses, a store that all copies share in the place of `memoryStore()`, and the secrets there. [An app of your own](README.md) has the list under "Before it is for real".
