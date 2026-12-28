// An app that uses packages/js, on Node, on Bun and on the Workers runtime, with the real program and
// a browser. scripts/test-js builds the library and runs these.

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { Device } from "../device.ts";
import { expect, setUp, test } from "../hallkeep.ts";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const library = `${root}packages/js`;
const address = "robin@example.com";

const RUNTIMES = {
  node: ["node", "test/app/node.js"],
  bun: ["bun", "test/app/bun.js"],
  workers: ["node", "test/app/workers.js"],
} as const;

interface App {
  process: ChildProcess;
}

function freePorts(count: number): number[] {
  return execFileSync(`${root}scripts/free-ports`, [`${count}`], { encoding: "utf8" }).trim().split(" ").map(Number);
}

/** Starts a program of the library's folder, and waits until it says that it listens. */
async function run([program, script]: readonly [string, string], env: NodeJS.ProcessEnv): Promise<App> {
  const child = spawn(program, [script], {
    cwd: library,
    env: { ...process.env, ...env },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let said = "";
  child.stderr.on("data", (text) => {
    said += text;
  });
  await new Promise<void>((started, failed) => {
    child.stdout.on("data", (text) => {
      if (`${text}`.includes("listening")) started();
    });
    child.on("exit", (code) => failed(new Error(`${script} ended (${code}):\n${said}`)));
  });
  return { process: child };
}

/** Starts the test app at `url`. */
function start(runtime: keyof typeof RUNTIMES, url: string, settings: object) {
  const app = { ...settings, url, secret: randomBytes(32).toString("base64") };
  return run(RUNTIMES[runtime], { APP: JSON.stringify(app) });
}

async function stop(app: App | undefined) {
  if (!app || app.process.exitCode !== null) return;
  app.process.kill("SIGTERM");
  await once(app.process, "exit");
}

/** The answer of a page of the app, asked from the browser with its cookies. */
async function ask(page: Page, url: string) {
  const answer = await page.context().request.get(url, { maxRedirects: 0 });
  return { status: answer.status(), body: await answer.json().catch(() => null) };
}

async function passkey(page: Page) {
  await page.getByRole("button", { name: "Use your passkey" }).click();
}

for (const runtime of Object.keys(RUNTIMES) as (keyof typeof RUNTIMES)[]) {
  test(`on ${runtime}: sign in, refresh, check a token and sign out both ways`, async ({
    hallkeep,
    device,
    page,
  }) => {
    await setUp(hallkeep, page);
    hallkeep.run("vouch", address, "--yes");
    hallkeep.manage();
    await hallkeep.agentsWaitForNobody();

    const urls = freePorts(2).map((port) => `http://127.0.0.1:${port}`);
    const [settings, others] = ["notes", "wiki"].map((name, i) => {
      const url = urls[i]!;
      const made = JSON.parse(
        hallkeep.run(
          ...["app", "add", name, "--title", name === "notes" ? "Notes" : "Wiki"],
          ...["--redirect", `${url}/auth/callback`, "--logout", `${url}/`],
          ...["--tell-sign-out", `${url}/auth/backchannel`, "--offline-access", "--json"],
        ),
      );
      hallkeep.run("access", "grant", "--app", name, "--person", address);
      const { client_id, client_secret } = made.settings;
      return { issuer: hallkeep.address, clientId: client_id, clientSecret: client_secret };
    });

    let app: App | undefined;
    let other: App | undefined;
    try {
      app = await start(runtime, urls[0]!, settings!);
      other = await start(runtime, urls[1]!, others!);
      const signedIn = page.getByText(`Signed in as Robin Vega, ${address}`);
      const link = page.getByRole("link", { name: "Sign in" });

      // Signing out of Hallkeep, so that signing in to the app asks for the passkey.
      await page.getByRole("button", { name: "Sign out" }).click();
      await page.goto(`${urls[0]}/reports`);
      await link.click();
      await passkey(page);
      await expect(page).toHaveURL(`${urls[0]}/reports`);
      await expect(signedIn).toBeVisible();

      const me = await ask(page, `${urls[0]}/me`);
      expect(me.body).toMatchObject({ name: "Robin Vega", email: address, emailVerified: true });
      expect(me.body.sub).toMatch(/^[0-9a-f-]{36}$/);
      const [cookie] = (await page.context().cookies(urls[0])).filter((one) => one.name.startsWith("hallkeep-"));
      expect(cookie).toMatchObject({ httpOnly: true, secure: true, sameSite: "Lax" });

      // Two processes of the app send the same refresh token at once, and nobody is signed out.
      for (const round of [1, 2]) {
        const both = await ask(page, `${urls[0]}/refresh`);
        expect([round, both.body]).toEqual([round, [me.body, me.body]]);
      }

      // Its API takes its own token, and not another app's.
      const mine = (await ask(page, `${urls[0]}/token`)).body.accessToken;
      const api = (token: string) =>
        page.context().request.get(`${urls[0]}/api`, { headers: { authorization: `Bearer ${token}` } });
      expect(await (await api(mine)).json()).toMatchObject({ sub: me.body.sub });
      await page.goto(`${urls[1]}/`);
      await link.click();
      await expect(signedIn).toBeVisible();
      const theirs = (await ask(page, `${urls[1]}/token`)).body.accessToken;
      const refused = await api(theirs);
      expect(refused.status()).toBe(401);
      expect((await refused.json()).error_description).toContain("for another app");

      // Signing out from the app: here, and at Hallkeep.
      await page.goto(`${urls[0]}/`);
      await page.getByRole("button", { name: "Sign out" }).click();
      await expect(page).toHaveURL(`${urls[0]}/`);
      await expect(link).toBeVisible();
      expect((await ask(page, `${urls[0]}/me`)).status).toBe(401);
      await link.click();

      // Two tabs that wait at Hallkeep's sign-in page both get in.
      const second = await page.context().newPage();
      await second.goto(`${urls[0]}/reports`);
      await second.getByRole("link", { name: "Sign in" }).click();
      await passkey(page);
      await expect(page).toHaveURL(`${urls[0]}/`);
      // It still asks. A tab has a device of its own in these tests, so the passkey is taken there.
      const there = await Device.in(page.context(), second);
      await device.giveAll(there);
      await passkey(second);
      await expect(second).toHaveURL(`${urls[0]}/reports`);
      await expect(second.getByText(`Signed in as Robin Vega, ${address}`)).toBeVisible();
      // And the passkey back, which counts its uses: an older copy of it would be taken for a stolen one.
      await device.forgetAll();
      await there.giveAll(device);
      await second.close();

      // Signing out from Hallkeep reaches the app.
      expect((await ask(page, `${urls[0]}/me`)).status).toBe(200);
      await page.goto(`${hallkeep.address}/apps`);
      await page.getByRole("button", { name: "Sign out" }).click();
      await expect.poll(async () => (await ask(page, `${urls[0]}/me`)).status).toBe(401);

      // And so does taking access away.
      await page.goto(`${urls[0]}/`);
      await link.click();
      await passkey(page);
      await expect(signedIn).toBeVisible();
      hallkeep.run("access", "remove", "--app", "notes", "--person", address);
      await expect.poll(async () => (await ask(page, `${urls[0]}/me`)).status).toBe(401);
      expect((await ask(page, `${urls[0]}/refresh`)).body).toEqual([null, null]);
    } finally {
      await stop(app);
      await stop(other);
    }
  });
}

// The first example of the README, as it is written there, but for the addresses.
test("the app of the README signs somebody in and out", async ({ hallkeep, device: _, page }) => {
  await setUp(hallkeep, page);
  hallkeep.run("vouch", address, "--yes");
  hallkeep.manage();
  await hallkeep.agentsWaitForNobody();

  const [port] = freePorts(1);
  const url = `http://localhost:${port}`;
  const made = JSON.parse(
    hallkeep.run(
      ...["app", "add", "notes", "--title", "Notes", "--redirect", `${url}/auth/callback`],
      ...["--logout", `${url}/`, "--tell-sign-out", `${url}/auth/backchannel`, "--offline-access", "--json"],
    ),
  );
  hallkeep.run("access", "grant", "--app", "notes", "--person", address);

  const [, written] = /```ts\n(.*?)```/s.exec(await readFile(`${library}/README.md`, "utf8"))!;
  const program = written!
    .replace("http://localhost:8080", hallkeep.address)
    .replaceAll("http://localhost:3000", url)
    .replace("port: 3000", `port: ${port}`);
  await mkdir(`${library}/test/app/made`, { recursive: true });
  await writeFile(`${library}/test/app/made/readme.ts`, `${program}console.log("listening");\n`);
  const app = await run(["bun", "test/app/made/readme.ts"], {
    CLIENT_ID: made.settings.client_id,
    CLIENT_SECRET: made.settings.client_secret,
    SECRET: randomBytes(32).toString("base64"),
  });
  try {
    await page.getByRole("button", { name: "Sign out" }).click();
    await page.goto(url);
    await page.getByRole("link", { name: "Sign in" }).click();
    await passkey(page);
    await expect(page.getByText("Hello Robin Vega")).toBeVisible();
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByRole("link", { name: "Sign in" })).toBeVisible();
  } finally {
    await stop(app);
  }
});
