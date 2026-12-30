# For an agent: add sign-in with Hallkeep to an app

You are to add sign-in to a TypeScript or JavaScript app that has a server. Read this page to its end before you change anything, then [the README of the library](../../packages/js/README.md) (`packages/js/README.md`), which has every function and its rules. When you want to see a whole app, read [`examples/app/app.ts`](../../examples/app/app.ts) and `notes.ts` beside it.

Stop and say so when the app is only code in a browser, or stands under a path such as `https://example.com/tasks`: the library is not for those yet.

## 1. Find out

Read the app first: every address that it answers, where it keeps data, what reads a request's body, how its tests start it, and whether anything checks its types. Then ask your person, once and together, only for what you could not find:

| Ask | When nobody can say |
|---|---|
| The address of the Hallkeep, and a key: `HALLKEEP_SERVER` and `HALLKEEP_KEY` | You cannot go on. `hallkeep whoami` says whether they work |
| Do only your colleagues use the app, or several customers? | Only colleagues, but keep the data by organization all the same |
| What may somebody do who has no role, and what takes one? | Everybody who has the app reads. Changing anything takes the role `editor` |
| Whose is the data that is there already? | The organization that `hallkeep organization show` names. Say that you did so. Its id is another one in each Hallkeep: see step 3 of "Change the app" |
| Is this the Hallkeep that the app will use for real, or one to try on? | One to try on |

`hallkeep` is one program. Where it is not on the path, ask for it, or build it in the repository of Hallkeep with `cargo build` (`target/debug/hallkeep`).

**The library is on no registry yet.** It is built and installed by its path:

```sh
(cd ../hallkeep/packages/js && bun install && bun run build)
npm install --install-links ../hallkeep/packages/js
```

`--install-links` makes a copy. Without it npm only links to the folder, which then has to stay as it is, and an app with React gets two of them. After a change in the library, build it and install it again.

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
echo >> .env   # what is there may not end its last line
jq -r '"HALLKEEP_ISSUER=\(.settings.issuer)\nHALLKEEP_CLIENT_ID=\(.settings.client_id)\nHALLKEEP_CLIENT_SECRET=\(.settings.client_secret)"' hallkeep-app.json >> .env
echo "HALLKEEP_SECRET=$(openssl rand -base64 32)" >> .env
echo "APP_URL=http://localhost:3000" >> .env   # the app's own address, for `url` in step 3
rm hallkeep-app.json
```

Bun reads `.env` by itself. **Node does not:** start the app with `node --env-file=.env`, in `package.json` too.

Then the roles, and who has access. Nobody has, not even an owner:

```sh
hallkeep app-role add tasks-dev editor --title Editor
hallkeep access grant --app tasks-dev --person robin@example.com --role editor
```

**Exit code 9 means that a person has to say yes.** Nothing was done, and a link was printed. Give it to your person, and do not send the command again: Hallkeep does it when they have said yes. `hallkeep approval show <id>` says what has become of it. Do not look for another way to the same thing.

**Another customer** is `hallkeep app customers add tasks-dev --title "Lakeside Bakery" --owner june@example.com`, once your person wants a real one. With your key it is not done at once: it waits for a person (9). That changes only when a person turns on `hallkeep app customers on tasks-dev`, from when a key that names the app makes the customer at once and a letter goes to a real person. Where that Hallkeep has no mail server, as `scripts/demo` has none, it is refused with `no_mail_server` (6) until whoever runs it names one. Do not wait with it: nothing in the app needs to know a customer beforehand, so go on with step 3. The tests of step 4 have two organizations without it, and so does `scripts/demo`, below.

**Inviting a colleague from the app,** when your person wants it ("An invitation from the app", in 3), takes one more key, of the app alone: `hallkeep key create tasks-dev --role admin --app tasks-dev`. It waits for a person too. It is a secret of the app's server and not yours to use.

**Customers who sign up by themselves,** when your person wants it, take `hallkeep app sign-up tasks-dev --own --keeps-apart` and a link to `hallkeep.signUpPath()` on the app's first page, where no organization is named. It always waits for a person, because `--keeps-apart` is their word that nobody sees another customer's data: ask for it only once the tests of step 4 say so. Whoever signs up owns an organization of their own and has the app without a role, so tell them where they give themselves one. [The example](../../examples/app/pages.ts) does, in `toRole`. It takes a mail server as well.

## 3. Change the app

In this order. Each step leaves an app that runs.

1. **Make `hallkeep` in a function of the settings,** in a file of its own, and call it once, where the app starts. Tests import that file too, and they have no settings:

   ```ts
   export const makeHallkeep = (settings: { issuer: string; clientId: string; clientSecret: string; secret: string; url: string }) =>
     createHallkeep({ ...settings, store: memoryStore(), roles: ["editor"] });
   export type Hallkeep = ReturnType<typeof makeHallkeep>;
   ```

   A setting that is missing stops the app at the start, with its name. The library refuses `http` in `issuer` and `url` unless it is `localhost`, and a `secret` of less than 32 bytes in base64.
2. **`handle` before everything,** also before whatever reads a request's body: Hallkeep tells of a sign-out in one. The README has it for Bun, Node, Express and Workers.
3. **Give all data an organization.** A column `organization_id` in every table that people see something of, filled for what is there, and never empty. Then **the organization is the first argument of every function that reads or writes,** and stands in every `WHERE`, also where there is an id: `WHERE organization_id = ? AND id = ?`. Do it so that a call without it does not compile. Node and Bun only take the types out and check none, so let the tests run `tsc --noEmit` too, or have each of these functions throw when the organization is empty.

   **Data that is there already is moved once, to the id that the real Hallkeep has.** An organization has another id in every Hallkeep, so what is moved to the id of one to try on belongs to nobody in the real one: it is all there, and no page shows it. So the id is a setting that whoever runs the move gives, and is written nowhere in it. When the data already says which customer it is of, one id would mix them up: the setting then has an id for each customer, and the move stops at one that it has no id for. Move a copy to try, and throw it away: never go on with a database that was used at another Hallkeep. The move stops when it finds an organization in the data already.
4. **Ask for the session at every address,** and refuse without it. Go through the list of step 1 and leave none out: pages, forms, what scripts fetch, files, sockets.

   ```ts
   const session = await hallkeep.session(request, { organization });
   ```

   - Only colleagues: `organization` is the id from `hallkeep organization show`, in a setting of the app.
   - Several customers: it is in the address, `/o/<id>/tasks` and `/api/o/<id>/tasks`. The front page leads whoever is signed in to `/o/${session.organization.id}/tasks`.

   Without a session a page leads to `hallkeep.signInPath(path, { organization })`, and what a script fetches gets 401.
5. **From there on use `session.organization.id`,** and not the address, the body or a header.
6. **Look at the role in each address that changes something:** `session.hasRole("editor")`, else 403. **A role that is taken away alone counts at the next refresh, up to five minutes later, while the whole app that is taken away counts at once:** so before what cannot be undone, such as deleting, take `refresh` in the place of `session`, which asks Hallkeep at that moment. Hide the button as well, for whoever reads only.
7. **Turn away what another host sends:** whatever is not `GET` or `HEAD` needs `Sec-Fetch-Site: same-origin`. Where that header is missing, `Origin` has to be the app's own address. Anything else gets 403. The README has the three lines, under "Your own forms".
8. **Who did it** is `session.person.sub`, with `session.person.name` to show. Take away any field where people typed who they are.
9. **Catch `HallkeepError`** around all of it: `hallkeep.problem(error, request)` for a page, `error.response()` for a script or an API. Do not turn it into "not signed in": somebody who is at another customer in this browser, or whose Hallkeep does not answer, is signed in.
10. **Send `cache-control: no-store`** with every page, file and answer behind signing in, **and let each page ask again when it is seen again.** The first empties the button Back once somebody signed out in the app. It does not in Chromium when they signed out in Hallkeep or lost the app, because no cookie changed. The lines for it are in the README, under "A page that is seen again"; `HallkeepProvider` does it by itself.
11. **Let no error end the app.** Express 4 does not catch what an `async` function throws, and then one address of another organization ends Node for everybody. The README has `caught` for it.
12. **Signing out** is a form that sends a `POST` to `hallkeep.signOutPath`. With several customers there is one more, to `hallkeep.switchPath`.

**An invitation from the app,** only when your person asked for it. It works at organizations that were made for the app (`hallkeep app customers add`), where Hallkeep has a mail server, and is one request from the app's server:

```ts
await fetch(`${issuer}/api/v1/organizations/${maker}/apps/${app}/customers/${session.organization.id}/invitations`, {
  method: "POST",
  headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
  body: JSON.stringify({ address }), // without a role
});
```

`maker` is the organization that the app belongs to. [examples/app/invite.ts](../../examples/app/invite.ts) has it whole, with the refusals.

- **The key stays on the server.** It can invite people at every customer of the app, and it reads what an admin of the maker reads. It goes into no page, no log and no answer. Make it for this app alone, with `--app`.
- **Who may invite is a role of the app, and they give no role.** An invitation lets somebody in at that customer. In the example, editors invite, and whoever they invite only reads. So nobody passes on more than they were trusted with, and who writes stays for the customer's admins to say. Ask with `refresh` whether they still have the role: a letter cannot be taken back.
- **What an admin there took away stays away.** Hallkeep answers `their_admin_decides` (409). Say "ask an admin of your organization", and look for no other way.
- **Do not say whether the address is known.** The answer is the same for somebody who belongs there already and for somebody who is new, and so is what the app says.

**A link into the customer's own pages** is `<issuer>/console/<the organization's id>/people`. There its admins say who belongs to it, who has the app and as what. The app does not know who is an admin, so it shows the link to everybody and says whom it is for.

Never:

- find or join anybody's data by `email`, `name` or `sub` alone, or by the `title` or `name` of an organization
- take the organization or a role from a header, a cookie of your own, or what the browser sent, without the session asked for at that one
- write a session, an access token or a role into a page, a log or your own database. `hallkeep.forBrowser(session)` is what a page may have
- write anything of the protocol yourself, or turn off a check to get past an error

## 4. Try it

**Without a person.** Give the app a stand-in in its own tests, so that they need no Hallkeep. Nothing is asked when `hallkeep` is made, so made-up settings do:

```ts
const hallkeep = makeHallkeep({
  issuer: "https://login.example.com",
  clientId: "tasks",
  clientSecret: "made up",
  secret: randomBytes(32).toString("base64"),
  url: "http://localhost:3000",
});

/** Ana, signed in at one organization. `now` is what Hallkeep says of her roles when it is asked by `refresh`. */
function signedIn(id: string, roles: string[], now = roles): Hallkeep {
  const as = (has: string[]) => async (_request: Request, at?: { organization?: string }) => {
    if (at && at.organization !== id) throw new HallkeepError("organization", "Another organization.", { organization: at.organization ?? "" });
    return {
      person: { sub: "person-1", name: "Ana <Duarte>" },
      organization: { id, name: "lakeside-bakery", title: "Lakeside <Bakery>" },
      roles: has,
      hasRole: (role: string) => has.includes(role),
      accessToken: "",
      expiresAt: new Date(Date.now() + 300_000),
    };
  };
  return { ...hallkeep, session: as(roles), refresh: as(now) } as unknown as Hallkeep;
}
```

`hallkeep` itself is the app with nobody signed in. Write these tests, and see each go red when you take out the line that it is for:

- [ ] Nobody signed in: every address of your list leads to signing in or gives 401, and none gives data.
- [ ] The same person at two organizations: what is kept at one is not in any list of the other, and its id gives 404 there, for reading, changing and deleting.
- [ ] Signed in at one organization, with an address of the other: 409, nothing is changed, and the app answers the next request.
- [ ] Several customers: every page behind signing in has the form to `hallkeep.switchPath`, and the front page leads to the organization where somebody is now, tried with two stand-ins, one at each.
- [ ] Somebody without the role: 403 at every address that changes something, also without the button.
- [ ] **A role that was taken away a minute ago:** with `signedIn(id, ["editor"], [])`, each address that does what cannot be undone gives 403, and nothing is gone. It goes red when one of them takes `session` in the place of `refresh`.
- [ ] A `POST` with `Sec-Fetch-Site: same-site`, one with neither that nor `Origin`, and one with only the `Origin` of another host: 403.
- [ ] An invitation, where the app has one: 403 without the role and with one that was taken away a minute ago, 409 for another customer, and the key in no page and no answer.
- [ ] Every address of your list that gives data sends `cache-control: no-store`, and every page has the script that asks again, or the provider.
- [ ] A name and a title with `<` in them stand in every page as text.
- [ ] The data from before belongs to the organization whose id was given, after the change ran on a copy of it. Run again, it changes nothing.

**With the real Hallkeep,** still without a person:

```sh
curl -si http://localhost:3000/ | head -1                      # no data in it
curl -si http://localhost:3000/auth/sign-in | grep -i '^location'   # leads to your Hallkeep
curl -sL -c jar -b jar http://localhost:3000/auth/sign-in | grep -i '<title>'; rm jar
```

The last one says `Sign in to Tasks (dev)`. When it says `This app cannot sign you in yet`, an address or a setting is not as Hallkeep has it: `hallkeep app show tasks-dev`.

**As made-up people, on `scripts/demo`.** That is a Hallkeep to try on, in its repository, where nobody is real. When yours is one, you can be them, also where a person has to say yes. **On any other Hallkeep you never are:** not with a passkey that you made, and not at a link that is for somebody.

```sh
scripts/demo                      # prints the address, and a key for you
scripts/demo customer tasks-dev   # once the app and its roles are there
```

The second opens the app to another organization, Lakeside Bakery, and prints three links: Ana Duarte's at Northwind Dental, where she has every role, Ana's at Lakeside Bakery, where she has none, and June Abara's, who owns Lakeside Bakery and has every role. So there is one person at two organizations, and somebody whose data she must not reach. The app was added by you, and its owner here is Robin Vega.

**Ana has the app at Northwind Dental through a group, `app-writers`,** and at Lakeside Bakery through `app-readers`. To see that somebody is out, take her out of the group: `hallkeep group remove-member app-writers --person ana@example.com`. Taking access from her by herself takes nothing. From then on the front page of your app signs her in at Lakeside Bakery, where she still has it. `hallkeep access who tasks-dev` says through what each person has the app, and `hallkeep access what ana@example.com` the same for one person.

**To say yes as Robin** (exit code 9), take `scripts/demo link`. It prints a link that lets you in as them, once and within an hour. In the script below:

```js
const robin = await person(link); // what scripts/demo link printed
await robin.goto(waiting); // what the command printed with exit code 9
await robin.getByRole("button", { name: /^Yes/ }).click();
```

The script comes in as all three. With `npm install --no-save playwright` and `npx playwright install chromium`:

```js
// people.mjs: node people.mjs LINK LINK LINK, in the order in which they were printed. Each works once.
import { chromium } from "playwright";

const app = "http://localhost:3000";
const browser = await chromium.launch();

/** Somebody with a device of their own, who makes a passkey at their link. */
async function person(link) {
  const page = await (await browser.newContext()).newPage();
  const device = await page.context().newCDPSession(page);
  await device.send("WebAuthn.enable");
  const options = { protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true };
  await device.send("WebAuthn.addVirtualAuthenticator", { options });
  await page.goto(link);
  const old = page.getByRole("radio", { name: /^Keep/ }); // an owner's link asks what becomes of the old keys
  if (await old.count()) await old.check();
  await page.getByRole("button", { name: /passkey/ }).first().click();
  await page.waitForURL((url) => !/^\/(invitation|recover)/.test(url.pathname));
  return page;
}

const [anaHere, anaThere, juneThere] = process.argv.slice(2);
const ana = await person(anaHere);
await ana.goto(anaThere);
await ana.getByRole("button", { name: "Join as Ana Duarte" }).click();
await ana.waitForURL((url) => !url.pathname.startsWith("/invitation"));
const june = await person(juneThere);

await june.goto(`${app}/auth/sign-in`); // she is in the app now, at Lakeside Bakery
await ana.goto(`${app}/auth/sign-in`); // and Ana is asked where
await ana.getByRole("link", { name: "Open it in Northwind Dental" }).click();
// From here on it is your app. Let June write. Let Ana write at Northwind Dental, go over with your button,
// read June's at Lakeside Bakery and change nothing there, by the pages and by addresses that you send with
// ana.context().request. Then back, and what is hers is there again.
await browser.close();
```

**With a person.** Real people sign in by themselves: it takes their passkey. Ask yours to open the app in Chrome or Firefox, sign in, change something and sign out. Then `hallkeep app show tasks-dev --json` has `"ever_worked": true` under `sign_ins`. When it did not work, ask for the reference on the page: `hallkeep explain <reference>` says why, and what mends it.

## 5. Say what you did

- What of the app now takes signing in, which role does what, and whose the old data is.
- What you decided because nobody said.
- What you tried, what only a person can try, and what you did not try.
- What is left for the real place: an app of its own in Hallkeep with its `https` addresses, a store that all copies share in the place of `memoryStore()`, and the secrets there. [An app of your own](README.md) has the list under "Before it is for real".
