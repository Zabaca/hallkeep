// SimpleSAMLphp, set up by its own guide. scripts/test-saml-apps simplesamlphp runs it.

import { expect, test } from "@playwright/test";
import { answers, appUrl, browserSettings, compose, inside, invite, keptOut, type Person } from "../apps/common.ts";
import { add, changesCertificate, give, goesOverByItself, inTheApp, isTurnedOffAndOn, leaveApp, openFromMyApps, start } from "./common.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure" });

let owner: Person;
const metadata = `${appUrl}/simplesaml/module.php/saml/sp/metadata/default-sp`;

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length > 0) console.log(compose("logs", "--tail", "40", "app", "hallkeep"));
});

async function getsIn(person: Person) {
  await leaveApp(person);
  await person.page.goto(appUrl);
  return JSON.parse(await inTheApp(person.page));
}

test("it is added by what it says of itself, and reads what Hallkeep says", async ({ browser }) => {
  owner = await start(browser);
  await answers(owner.page, new URL(metadata).pathname);
  add("wiki", metadata, "--title", "Wiki", "--attribute", "mail=address", "--attribute", "displayName=name");
  give("wiki", owner);
  inside("app", "/fetch");
});

test("the owner signs in from the app, and from their page of apps", async () => {
  // Hallkeep's pages tell no other site where somebody comes from, so a browser says "null" here. An app that takes
  // forms only from places it knows would mind.
  const posted = owner.page.waitForRequest((one) => one.method() === "POST" && one.url().startsWith(appUrl));
  const robin = await getsIn(owner);
  expect(await (await posted).headerValue("origin")).toBe("null");
  expect(robin.name).toBe("robin@example.com");
  expect(robin.attributes).toEqual({ mail: ["robin@example.com"], displayName: ["Robin Vega"] });
  await leaveApp(owner);
  await openFromMyApps(owner, "Wiki");
  expect(JSON.parse(await inTheApp(owner.page))).toEqual(robin);
});

test("somebody who was not chosen is kept out", async ({ browser }) => {
  const sam = await invite(browser, "sam@example.com", "Sam Ito");
  await sam.page.goto(appUrl);
  await keptOut(sam.page);
});

test("it goes over to another certificate by itself, and reads both while it stays", async () => {
  await goesOverByItself(
    "wiki",
    () => void inside("app", "/fetch"),
    async () => expect((await getsIn(owner)).name).toBe("robin@example.com"),
  );
});

test("the certificate is changed, with both in between", async () => {
  await changesCertificate(
    () => void inside("app", "/fetch"),
    async () => expect((await getsIn(owner)).name).toBe("robin@example.com"),
    async () => {
      await leaveApp(owner);
      await owner.page.goto(appUrl);
      await expect(owner.page.getByText("Unable to validate certificate signature")).toBeVisible();
    },
  );
});

test("nobody comes in while the app is turned off", async () => {
  await isTurnedOffAndOn("wiki", owner, () => owner.page.goto(appUrl), async () => void (await getsIn(owner)));
});
