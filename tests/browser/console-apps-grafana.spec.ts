// A real Grafana, added in the console as somebody would who has never set up single sign-on: copy
// two values into it, try it, answer the one question, and let others in. scripts/test-containers
// runs it, on a copy of compose.yaml and examples/grafana.

import { rmSync, writeFileSync } from "node:fs";
import { expect, type Page, test } from "@playwright/test";
import { Device, linkIn, setUpAt } from "./device.ts";
import { compose as composeIn } from "./network.ts";

const checkout = process.env.CHECKOUT ?? "";
const example = `${checkout}/examples/grafana`;
const hallkeep = `http://localhost:${process.env.HALLKEEP_PORT}`;
const grafana = `http://localhost:${process.env.GRAFANA_PORT}`;

const compose = (...words: string[]) => composeIn(checkout, words);
const composeThere = (...words: string[]) => composeIn(example, words);

async function copy(page: Page, what: string): Promise<string> {
  await page.getByRole("button", { name: `Copy ${what}`, exact: true }).click();
  return page.evaluate(() => navigator.clipboard.readText());
}

/**
 * What the C library of the running image goes by, which it says itself. A name that it does not know it would
 * leave out without a word.
 */
function memorySettings(): string {
  const loader =
    process.arch === "arm64" ? "/lib/ld-linux-aarch64.so.1" : "/lib64/ld-linux-x86-64.so.2";
  return compose("exec", "-T", "hallkeep", loader, "--list-tunables");
}

/** Opens Grafana from the console, and presses its button that signs in with Hallkeep. */
async function signInFrom(page: Page): Promise<Page> {
  const [tab] = await Promise.all([
    page.context().waitForEvent("page"),
    page.getByRole("link", { name: /^Open Grafana/ }).click(),
  ]);
  await tab.getByRole("link", { name: "Sign in with Hallkeep" }).click();
  return tab;
}

// The other tests of this run start from nothing, and on the same ports.
test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length > 0) {
    console.log(composeThere("logs", "--tail", "100", "hallkeep", "grafana"));
  }
  composeThere("--profile", "grafana", "down", "--volumes");
  rmSync(`${example}/.env.grafana`, { force: true });
});

test("Grafana is added in the console, tried, and opened", async ({ browser }) => {
  test.setTimeout(20 * 60_000);
  const context = await browser.newContext({ permissions: ["clipboard-read", "clipboard-write"] });
  const page = await context.newPage();
  await Device.in(context, page);

  compose("build");
  compose("up", "--detach");
  let said = "";
  await expect
    .poll(() => {
      said = compose("logs", "--no-log-prefix", "hallkeep");
      return said;
    })
    .toContain("/setup/");
  // Without them it keeps several times as much memory (docs/numbers.md, "Memory").
  const memory = memorySettings();
  expect(memory).toContain("glibc.malloc.arena_max: 0x1 ");
  expect(memory).toContain("glibc.malloc.mmap_threshold: 0x100000 ");
  expect(memory).toContain("glibc.malloc.hugetlb: 0x1 ");
  await setUpAt(linkIn(said), page);
  // Grafana takes nobody without an email address, and Hallkeep names only one that is known to be
  // theirs. That is said at the machine, as examples/grafana does.
  compose("exec", "-T", "hallkeep", "hallkeep", "vouch", "robin@example.com", "--yes");

  await page.goto(`${hallkeep}/console`);
  await page.getByRole("link", { name: "Add an app" }).click();
  await page.getByRole("button", { name: /Any app with OpenID Connect/ }).click();
  await page.getByLabel("What is it called?").fill("Grafana");
  await page.getByLabel("Its address").fill(grafana);
  await page.getByLabel("Yes", { exact: true }).check();
  await page.getByRole("button", { name: "Add the app" }).click();

  const id = await copy(page, "Client ID");
  const secret = await copy(page, "client secret");
  await page.getByRole("button", { name: "I have saved it" }).click();
  const settings = `GF_AUTH_GENERIC_OAUTH_CLIENT_ID=${id}\nGF_AUTH_GENERIC_OAUTH_CLIENT_SECRET=${secret}\n`;
  writeFileSync(`${example}/.env.grafana`, settings, { mode: 0o600 });
  composeThere("--profile", "grafana", "up", "--detach");
  const up = () => page.request.get(`${grafana}/api/health`).then((answer) => answer.ok());
  await expect.poll(() => up().catch(() => false), { timeout: 4 * 60_000 }).toBe(true);

  // Grafana comes back to a page of its own, which nobody was asked to know.
  const first = await signInFrom(page);
  await expect(first.getByText("This app cannot sign you in yet")).toBeVisible();
  await first.close();
  await expect(page.getByText("Grafana wants people sent back to")).toContainText(
    "/login/generic_oauth",
  );
  await page.getByRole("button", { name: "Allow it" }).click();
  await expect(page.getByText("Done. Now open Grafana again.")).toBeVisible();

  const second = await signInFrom(page);
  await expect(second).toHaveURL((url) => url.origin === grafana && url.pathname === "/");
  const seen = await (await second.request.get(`${grafana}/api/user`)).json();
  expect(seen).toMatchObject({ email: "robin@example.com", name: "Robin Vega" });
  await second.close();
  await expect(page.getByText("You signed in to Grafana just now.")).toBeVisible();

  // And others are let in.
  const made = await page.request.post(`${hallkeep}/api/v1/organizations/northwind-dental/groups`, {
    headers: { origin: hallkeep },
    data: { name: "staff", title: "Staff" },
  });
  expect(made.ok()).toBe(true);
  await page.getByLabel("Let someone in").fill("Staff");
  await page.getByRole("button", { name: "Let in" }).click();
  const who = page.getByRole("list", { name: "Who can use it", exact: true });
  await expect(who.getByRole("listitem")).toHaveCount(2);
  await context.close();
});
