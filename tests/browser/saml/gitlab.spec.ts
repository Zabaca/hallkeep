// A whole GitLab of one's own, set up by the `saml` part of templates/apps/gitlab.json and what it writes of groups.
// scripts/test-saml-apps gitlab runs it.

import { writeFileSync } from "node:fs";
import { expect, type Page, test } from "@playwright/test";
import { appUrl, browserSettings, compose, hk, inside, invite, keptOut, type Person, tries } from "../apps/common.ts";
import {
  add,
  changesCertificate,
  give,
  goesOverByItself,
  isTurnedOffAndOn,
  leaveApp,
  login,
  openFromMyApps,
  start,
} from "./common.ts";

test.describe.configure({ mode: "serial" });
test.use({ ...browserSettings, screenshot: "only-on-failure", actionTimeout: 60_000 });

interface Account {
  id: number;
  email: string;
  name: string;
  external: boolean;
  identities: { extern_uid: string }[];
}

const password = "seven-green-boats-4711";
let owner: Person;
let sam: Person;
let admin: Page;
let before: { id: number };

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length > 0) console.log(compose("logs", "--tail", "60", "app", "hallkeep"));
});

/** Writes gitlab.rb. `joins` is whether somebody gets the account that already has their address. */
function writeSettings(certificate: string, joins = true) {
  const { sign_in_address } = login();
  writeFileSync(
    `${tries}/given/gitlab.rb`,
    `external_url '${appUrl}'
nginx['listen_port'] = 80
nginx['listen_https'] = false
letsencrypt['enable'] = false
gitlab_rails['initial_root_password'] = '${password}'
puma['worker_processes'] = 0
sidekiq['concurrency'] = 5
prometheus_monitoring['enable'] = false
gitlab_kas['enable'] = false
gitlab_rails['omniauth_allow_single_sign_on'] = ['saml']
gitlab_rails['omniauth_block_auto_created_users'] = false
gitlab_rails['omniauth_auto_link_saml_user'] = ${joins}
gitlab_rails['omniauth_providers'] = [{
  name: 'saml',
  label: 'Hallkeep',
  groups_attribute: 'groups',
  external_groups: ['guests'],
  args: {
    assertion_consumer_service_url: '${appUrl}/users/auth/saml/callback',
    ${certificate},
    idp_sso_target_url: '${sign_in_address}',
    issuer: '${appUrl}',
    name_identifier_format: 'urn:oasis:names:tc:SAML:2.0:nameid-format:persistent'
  }
}]
`,
  );
}

/** The one certificate that GitLab's own page has room for. */
const oneCertificate = () => `idp_cert_fingerprint: '${login().keys.find((one) => one.state === "active")?.certificate.fingerprint}'`;

/** Every certificate that Hallkeep names now. GitLab's page does not say that it takes several, and with one alone
 * everybody is out while the key is changed. */
const eachCertificate = () =>
  `idp_cert_multi: { signing: [${login().keys.map((one) => JSON.stringify(one.certificate.pem))}], encryption: [] }`;

const runs = (page: Page) =>
  expect
    .poll(() => page.goto(`${appUrl}/users/sign_in`).then((answer) => answer?.status()).catch(() => 0), {
      timeout: 15 * 60_000,
      intervals: [3_000],
    })
    .toBe(200);

/** Has it read gitlab.rb again, as its docs say. That starts its web server anew too. To ask for that once more
 * while it starts can leave it hanging. */
async function reads() {
  inside("app", "gitlab-ctl", "reconfigure");
  await runs(admin);
}

const api = (page: Page, path: string, sent?: object) =>
  page.evaluate(
    async ({ path, sent }) => {
      const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content ?? "";
      const headers = { "Content-Type": "application/json", "X-CSRF-Token": token };
      const init = sent ? { method: "POST", headers, body: JSON.stringify(sent) } : {};
      return (await fetch(`/api/v4${path}`, init)).json().catch(() => null);
    },
    { path, sent },
  );

async function opens(person: Person) {
  await leaveApp(person);
  await person.page.goto(`${appUrl}/users/sign_in`);
  await person.page.getByRole("button", { name: "Hallkeep" }).click();
}

/** Whom GitLab takes somebody for, once its pages have stopped leading on. */
async function isIn(person: Person) {
  let who: Account | null = null;
  const ask = async () => {
    if (new URL(person.page.url()).origin === appUrl) who = await api(person.page, "/user").catch(() => null);
    return who?.id;
  };
  await expect.poll(ask, { timeout: 60_000 }).toBeTruthy();
  return who as unknown as Account;
}

async function getsIn(person: Person) {
  await opens(person);
  return isIn(person);
}

test("it is added by what it says of itself, and somebody had an account there before", async ({ browser }) => {
  test.setTimeout(20 * 60_000);
  owner = await start(browser, () => writeSettings(oneCertificate(), false));
  admin = await (await browser.newContext(browserSettings)).newPage();
  await runs(admin);
  const words = ["--title", "GitLab", "--attribute", "email=address", "--attribute", "name=name"];
  add("gitlab", `${appUrl}/users/auth/saml/metadata`, ...words, "--attribute", "groups=groups");
  give("gitlab", owner);

  await admin.getByLabel(/Username or primary email/i).fill("root");
  await admin.locator('input[type="password"]').fill(password);
  await admin.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect.poll(async () => (await api(admin, "/user").catch(() => null))?.username).toBe("root");
  // For the token of the page, without which nothing is taken from it.
  await runs(admin);
  const old = { email: "sam@example.com", username: "sam-ito", name: "Sam Ito", skip_confirmation: true };
  // Just started, it can take longer over one request than its web server allows, and has made the account all the
  // same or has not.
  const made = async () => {
    [before] = (await api(admin, `/users?search=${old.email}`)) ?? [];
    if (!before) await api(admin, "/users", { ...old, password });
    return before?.id;
  };
  await expect.poll(made, { timeout: 5 * 60_000, intervals: [2_000] }).toBeGreaterThan(1);
});

test("the owner signs in from the app, and from their page of apps", async () => {
  const robin = await getsIn(owner);
  expect([robin.email, robin.name, robin.external]).toEqual(["robin@example.com", "Robin Vega", false]);
  await leaveApp(owner);
  await openFromMyApps(owner, "GitLab");
  expect((await isIn(owner)).id).toBe(robin.id);
});

test("somebody who was not chosen is kept out, also of the account that they have there", async ({ browser }) => {
  sam = await invite(browser, "sam@example.com", "Sam Ito");
  await opens(sam);
  await keptOut(sam.page);
});

test("an account from before is joined only where GitLab is told to", async () => {
  hk("group", "add", "guests");
  hk("group", "add-member", "guests", "--person", sam.email);
  give("gitlab", sam);
  await opens(sam);
  await expect(sam.page.getByText("An account already exists with the email address")).toBeVisible();
  writeSettings(oneCertificate());
  await reads();
  const now = await getsIn(sam);
  expect(now.id).toBe(before.id);
  expect(now.external).toBe(true);
});

test("joining by address gives an account to whoever has the address next", async ({
  browser,
}) => {
  test.setTimeout(20 * 60_000);
  writeSettings(oneCertificate(), false);
  await reads();
  // GitLab knows them by their name id by now, so it is not needed for them any more.
  const old = await getsIn(sam);
  expect(old.id).toBe(before.id);

  hk("person", "end", sam.email, "--yes");
  const kim = await invite(browser, sam.email, "Kim Sato");
  give("gitlab", kim);
  await opens(kim);
  await expect(kim.page.getByText("An account already exists with the email address")).toBeVisible();

  writeSettings(oneCertificate());
  await reads();
  // Not even that it was somebody else's by their name id keeps it from them.
  const now = await getsIn(kim);
  expect([now.id, now.name]).toEqual([before.id, "Sam Ito"]);
  expect(now.identities[0]?.extern_uid).not.toBe(old.identities[0]?.extern_uid);

  // What does: an account that is blocked once somebody has left.
  await runs(admin);
  expect(await api(admin, `/users/${before.id}/block`, {})).toBe(true);
  await opens(kim);
  await expect(kim.page.getByText("Your account has been blocked")).toBeVisible();
});

test("it goes over to another certificate by itself, with both and with one", async () => {
  test.setTimeout(30 * 60_000);
  const tells = async (certificate: string) => {
    writeSettings(certificate, false);
    await reads();
  };
  await goesOverByItself("gitlab", () => tells(eachCertificate()), async () => void (await getsIn(owner)));

  // It has room for one, so nobody gets in from here on until Hallkeep is told that it has the new one.
  await tells(oneCertificate());
  hk("saml", "new-key");
  hk("saml", "sign-with", login().keys.find((one) => one.state === "next")?.id ?? "", "--apps-stay");
  await getsIn(owner);
  await tells(oneCertificate());
  await opens(owner);
  // Why, it says in other words than with several certificates. That it was the key is seen next.
  await expect(owner.page.getByText("Could not authenticate you from")).toBeVisible();
  hk("saml", "sign-with", login().keys.find((one) => one.state === "active")?.id ?? "", "--app", "gitlab");
  await getsIn(owner);
  hk("saml", "end-key", login().keys.find((one) => one.state === "former")?.id ?? "");
});

test("the certificate is changed, with both in between", async () => {
  test.setTimeout(20 * 60_000);
  await changesCertificate(
    async () => {
      writeSettings(eachCertificate(), false);
      await reads();
    },
    async () => void (await getsIn(owner)),
    async () => {
      await opens(owner);
      await expect(owner.page.getByText("Invalid signature on saml response")).toBeVisible();
    },
  );
});

test("nobody comes in while the app is turned off", async () => {
  await isTurnedOffAndOn("gitlab", owner, () => opens(owner), async () => void (await getsIn(owner)));
});
