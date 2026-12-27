// A filled Hallkeep to walk through by hand, not a test: `DEMO=1 scripts/test-browser demo.spec.ts`.
// It prints what to open and how to sign in, then every letter as it comes, until it is stopped.

import { App } from "./app.ts";
import { ask, northwind } from "./console.ts";
import { Device } from "./device.ts";
import { expect, Hallkeep, test } from "./hallkeep.ts";
import { digitsOf } from "./post.ts";

const ROBIN = "seven green boats";
const LENA = "seven blue boats";

test.skip(process.env.DEMO === undefined, "Started by hand, and left running.");

test("a demo, left running", async ({ hallkeep, device: _, page, browser }) => {
  test.setTimeout(0);
  const { home, people } = await northwind(hallkeep, page);
  hallkeep.manage();
  const say = (line: string) => process.stdout.write(`${line}\n`);

  // Robin signs in with a password and a second step too, so that a browser without a passkey gets in.
  await page.goto(`${hallkeep.address}/ways-in`);
  await page.getByRole("button", { name: "Send a code to it" }).click();
  await page.getByLabel("The six digits").fill(await hallkeep.mailbox.digits("robin@example.com"));
  await page.getByRole("button", { name: "This address is mine" }).click();
  await page.goto(`${hallkeep.address}/ways-in/password`);
  await page.getByLabel("Your new password").fill(ROBIN);
  await page.getByRole("button", { name: "Set it" }).click();
  await page.goto(`${hallkeep.address}/ways-in/second-step`);
  await page.getByText("I cannot use the picture").click();
  const key = await page.locator("code.secret").innerText();
  await page.getByLabel(/^The six digits/).fill(digitsOf(key));
  await page.getByRole("button", { name: "Turn it on" }).click();
  await expect(page.locator(".codes li")).toHaveCount(10);
  const codes = await page.locator(".codes li code").allInnerTexts();

  // An app that works, open to everyone.
  const clock = await App.add(hallkeep, "time-clock");
  hallkeep.run("app", "change", "time-clock", "--title", "Time clock");
  hallkeep.run("access", "grant", "--app", "time-clock", "--group", "everyone");
  await hallkeep.database`UPDATE apps SET launch_address = ${clock.address} WHERE name = 'time-clock'`;

  // And one that does not: it asks for an address that it does not have here, and Lena has no access.
  const metrics = await App.listen();
  const made = await ask<{ settings: { issuer: string; client_id: string; client_secret: string } }>(
    page,
    hallkeep,
    "POST",
    "/apps",
    { name: "metrics", title: "Metrics", oidc: { redirect_addresses: [`${metrics.address}/back`] } },
  );
  metrics.use(made.settings);
  await ask(page, hallkeep, "POST", "/access", { app: made.id, person: people.get("Ana Duarte") });

  hallkeep.run("person", "invite", "lena@example.com", "--group", "everyone");
  const lena = await (await browser.newContext()).newPage();
  await Device.in(lena.context(), lena);
  await lena.goto(await hallkeep.mailbox.invitation("lena@example.com"));
  await lena.getByRole("link", { name: "Set a password instead" }).click();
  await lena.getByLabel("Your name").fill("Lena Ortiz");
  await lena.getByLabel("Your new password").fill(LENA);
  await lena.getByRole("button", { name: "Join and sign in" }).click();
  await expect(lena).toHaveURL(/\/apps$/);
  await lena.context().close();

  const fresh = await Hallkeep.start();
  say(`
The console:        ${home}
Sign in at:         ${hallkeep.address}/sign-in  (Another way, then Use your password)
  owner             robin@example.com   ${ROBIN}
    then a recovery code, each once:  ${codes.join("  ")}
  member            lena@example.com    ${LENA}
An app that works:  ${clock.address}
One that does not:  ${metrics.address}
An empty Hallkeep, for the first hour (it needs a browser that can make a passkey; in Playwright,
"await context.credentials.install()" gives one):
                    ${await fresh.setupLink()}

Letters appear below. Stop with Ctrl-C.`);

  let [seen, seenFresh] = [hallkeep.mailbox.all().length, 0];
  // Eight hours, so that one that was forgotten ends.
  for (let looks = 0; looks < 8 * 60 * 30; looks++) {
    for (const letter of hallkeep.mailbox.all().slice(seen)) say(`\nTo ${letter.to}:\n${letter.text}`);
    for (const letter of fresh.mailbox.all().slice(seenFresh)) say(`\nTo ${letter.to}:\n${letter.text}`);
    [seen, seenFresh] = [hallkeep.mailbox.all().length, fresh.mailbox.all().length];
    await page.waitForTimeout(2000);
  }
  await fresh.stop();
});
