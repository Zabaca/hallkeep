// Apache with mod_auth_mellon, and two apps in it that call themselves the same. scripts/test-saml-apps mellon runs
// it.

import { writeFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { answers, appUrl, browserSettings, compose, hk, inside, invite, keptOut, type Person, tries } from "../apps/common.ts";
import { add, allowed, changesCertificate, give, goesOverByItself, inTheApp, isTurnedOffAndOn, leaveApp, openFromMyApps, start } from "./common.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure" });

let owner: Person;

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length > 0) console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

const metadata = (door: string) => `${appUrl}/${door}/mellon/metadata`;

async function getsIn(person: Person, door = "one") {
  await leaveApp(person);
  await person.page.goto(`${appUrl}/${door}`);
  return inTheApp(person.page, `/${door}`);
}

/** Its certificate, where the command finds it. It signs what it asks, and Hallkeep checks that. */
function signs(door: string): string[] {
  writeFileSync(`${tries}/given/${door}.pem`, inside("app", "cat", `/srv/app/${door}.cert`));
  return ["--certificate", `/given/${door}.pem`, "--checks-requests", "true"];
}

test("it is added by what it says of itself", async ({ browser }) => {
  owner = await start(browser);
  await answers(owner.page, "/one/mellon/metadata");
  add("one", metadata("one"), "--title", "The first", "--attribute", "mail=address", ...signs("one"));
  give("one", owner);
});

test("as it comes it asks for a new name at each sign-in, which there is not", async () => {
  await owner.page.goto(`${appUrl}/one`);
  // It is told in the way that SAML has for it, and says no more than this to whoever tried.
  await expect(owner.page.getByRole("heading", { name: "Unauthorized" })).toBeVisible();
  expect(owner.page.url()).toContain(appUrl);
  // Whoever looks after it reads what to change.
  const why = hk("explain", "--app", "one", "--person", owner.email);
  expect(why).toContain("names that are new at each sign-in (transient), and was set up here to get emailAddress.");
  expect(why).toContain("In The first, have it ask for emailAddress or persistent (NameIDFormat).");
  inside("app", "/names");
  inside("app", "apache2ctl", "graceful");
});

test("the owner signs in from the app, and from their page of apps", async () => {
  const robin = await getsIn(owner);
  expect(robin).toContain("MELLON_mail=robin@example.com");
  await leaveApp(owner);
  await openFromMyApps(owner, "The first");
  expect(await inTheApp(owner.page, "/one")).toContain("REMOTE_USER=robin@example.com");
});

test("a second app with the same id is another account, with people of its own", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  const words = ["--title", "The second", "--another-account", ...signs("two")];
  await allowed(owner, () => add("two", metadata("two"), ...words));
  give("two", sam);
  expect(await getsIn(owner, "one")).toContain("REMOTE_USER=robin@example.com");
  expect(await getsIn(sam, "two")).toContain("REMOTE_USER=sam@example.com");
  await leaveApp(sam);
  await sam.page.goto(`${appUrl}/one`);
  await keptOut(sam.page);
  await leaveApp(owner);
  await owner.page.goto(`${appUrl}/two`);
  await keptOut(owner.page);
});

const fetches = () => {
  inside("app", "/fetch");
  inside("app", "apache2ctl", "graceful");
};

test("it goes over to another certificate by itself, and reads both while it stays", async () => {
  await goesOverByItself("one", fetches, async () => void (await getsIn(owner)), ["two"]);
});

test("the certificate is changed, with both in between", async () => {
  await changesCertificate(
    fetches,
    async () => void (await getsIn(owner)),
    async () => {
      await leaveApp(owner);
      await owner.page.goto(`${appUrl}/one`);
      await expect(owner.page.getByRole("heading", { name: "Bad Request" })).toBeVisible();
    },
  );
});

test("nobody comes in while the app is turned off", async () => {
  await isTurnedOffAndOn("one", owner, () => owner.page.goto(`${appUrl}/one`), async () => void (await getsIn(owner)));
});
