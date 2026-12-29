// An app that uses packages/js, on Node, on Bun and on the Workers runtime, with the real program and
// a browser. scripts/test-js builds the library and runs these.

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { request } from "node:http";
import { connect } from "node:net";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { Device } from "../device.ts";
import { anotherOrganization } from "../app.ts";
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
      hallkeep.run("app-role", "add", name, "editor");
      hallkeep.run("access", "grant", "--app", name, "--person", address, "--role", "editor");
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
      expect(me.body.organization).toMatchObject({ name: "northwind-dental", title: "Northwind Dental" });
      expect(me.body.roles).toEqual(["editor"]);
      const [cookie] = (await page.context().cookies(urls[0])).filter((one) => one.name.startsWith("hallkeep-"));
      expect(cookie).toMatchObject({ httpOnly: true, secure: true, sameSite: "Lax" });

      // Two processes of the app send the same refresh token at once, and nobody is signed out.
      const { organization: here, roles: _, ...person } = me.body;
      for (const round of [1, 2]) {
        const both = await ask(page, `${urls[0]}/refresh`);
        expect([round, both.body]).toEqual([round, [person, person]]);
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

      // They belong to a second organization, and go over to it: Hallkeep asks which, and for no passkey.
      await anotherOrganization(hallkeep);
      const [south] = await hallkeep.database`SELECT id FROM organizations WHERE name = 'southwind'`;
      const at = (id: string) => ask(page, `${urls[0]}/at/${id}`);
      expect((await at(here.id)).body).toEqual({ mayWrite: true });
      expect(await (await api(mine)).json()).toMatchObject({ organization: { id: here.id } });
      await page.goto(`${urls[0]}/reports`);
      await page.getByRole("button", { name: "Another organization" }).click();
      await page.getByRole("link", { name: "Southwind" }).click();
      await expect(page).toHaveURL(`${urls[0]}/reports`);
      await expect(page.getByText("At Southwind")).toBeVisible();
      expect((await ask(page, `${urls[0]}/me`)).body).toEqual({
        ...person,
        organization: { id: south!.id, name: "southwind", title: "Southwind" },
        roles: [],
      });
      // A page of the first, from another tab, and the token of the sign-in that they left.
      expect(await at(here.id)).toMatchObject({ status: 409, body: { error: "organization" } });
      expect((await at(south!.id)).body).toEqual({ mayWrite: false });
      const who = (token: string) =>
        page.context().request.get(`${urls[0]}/api/who`, { headers: { authorization: `Bearer ${token}` } });
      expect((await who(mine)).status()).toBe(401);
      const now = (await ask(page, `${urls[0]}/token`)).body.accessToken;
      expect(await (await who(now)).json()).toMatchObject({ organization: { title: "Southwind" }, roles: [] });
      // A link to the first one goes nowhere by itself.
      const answer = await page.goto(`${urls[0]}/auth/sign-in?return_to=/reports&organization=${here.id}`);
      expect(answer?.status()).toBe(409);
      await page.getByRole("button", { name: "Go to the other organization" }).click();
      await expect(page).toHaveURL(`${urls[0]}/reports`);
      await expect(page.getByText("At Northwind Dental")).toBeVisible();
      expect((await at(here.id)).body).toEqual({ mayWrite: true });
      // From here on they have the one again.
      await hallkeep.database`DELETE FROM access WHERE organization_id = ${south!.id}`;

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

/** A request as anybody can send it to the app: any method, and any text where the path stands. */
function sent(port: number, method: string, path: string): Promise<number> {
  return new Promise((done, failed) => {
    const asking = request({ host: "127.0.0.1", port, method, path, agent: false }, (answer) => {
      answer.resume();
      done(answer.statusCode!);
    });
    asking.on("error", failed);
    asking.end();
  });
}

/** A form that stops after its first letters, when the line is cut. */
async function brokenOff(port: number) {
  const socket = connect(port, "127.0.0.1");
  await once(socket, "connect");
  const head = "POST /auth/backchannel HTTP/1.1\r\nHost: localhost\r\nContent-Length: 100\r\n\r\nlogout";
  await new Promise<void>((written) => socket.write(head, () => written()));
  socket.destroy();
}

// The README's example, on each of the two that run it as a server, as it is written there but for
// the addresses. Added to it is a clock that the test can move on, to when the access token is about
// to end.
const CLOCK = `const real = Date.now;
let ahead = 0;
Date.now = () => real() + ahead;
process.on("SIGUSR2", () => {
  ahead = 280_000;
  console.log("later");
});
`;

for (const runtime of ["bun", "node"] as const) {
  test(`the app of the README on ${runtime} signs in and out, and nothing that is sent ends it`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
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
    hallkeep.run("app-role", "add", "notes", "editor");
    hallkeep.run("access", "grant", "--app", "notes", "--person", address, "--role", "editor");

    const readme = await readFile(`${library}/README.md`, "utf8");
    const [example, onBun, onNode] = [...readme.matchAll(/```ts\n(.*?)```/gs)].map((found) => found[1]!);
    const program = `${CLOCK}${example}${runtime === "bun" ? onBun : onNode}console.log("listening");\n`
      .replace("http://localhost:8080", hallkeep.address)
      .replaceAll("http://localhost:3000", url)
      .replace("port: 3000", `port: ${port}`)
      .replace(".listen(3000)", `.listen(${port})`);
    const written = `test/app/made/readme-${runtime}`;
    await mkdir(`${library}/test/app/made`, { recursive: true });
    await writeFile(`${library}/${written}.ts`, program);
    // Node takes no types, so they are taken out as an app's build would.
    if (runtime === "node") {
      const build = ["build", `${written}.ts`, "--target", "node", "--packages", "external", "--outfile", `${written}.mjs`];
      execFileSync("bun", build, { cwd: library });
    }
    const app = await run([runtime, `${written}.${runtime === "node" ? "mjs" : "ts"}`], {
      CLIENT_ID: made.settings.client_id,
      CLIENT_SECRET: made.settings.client_secret,
      SECRET: randomBytes(32).toString("base64"),
    });
    const hello = page.getByText("Hello Robin Vega, at Northwind Dental");
    const mayWrite = page.getByText("You may write here.");
    try {
      await page.getByRole("button", { name: "Sign out" }).click();
      await page.goto(url);
      await page.getByRole("link", { name: "Sign in" }).click();
      await passkey(page);
      await expect(hello).toBeVisible();
      await expect(mayWrite).toBeVisible();

      expect(await sent(port!, "TRACE", "/")).toBe(200);
      expect(await sent(port!, "TRACE", "/auth/sign-out")).toBe(405);
      expect(await sent(port!, "GET", "/auth/sign-in?return_to=//")).toBe(303);
      expect(await sent(port!, "GET", "http://x/")).toBe(200);
      expect(await sent(port!, "OPTIONS", "*")).toBeLessThan(500);
      await brokenOff(port!);
      expect(await sent(port!, "GET", "/")).toBe(200);

      // Hallkeep answers nothing, just when the app has to ask it about somebody.
      hallkeep.hang();
      const moved = once(app.process.stdout!, "data");
      app.process.kill("SIGUSR2");
      await moved;
      const silent = await page.goto(url);
      expect(silent?.status()).toBe(503);
      await expect(page.getByText("Try again in a moment")).toBeVisible();
      hallkeep.wake();
      await page.goto(url);
      await expect(hello).toBeVisible();

      await page.getByRole("button", { name: "Sign out" }).click();
      await expect(page.getByRole("link", { name: "Sign in" })).toBeVisible();
    } finally {
      hallkeep.wake();
      await stop(app);
    }
  });
}
