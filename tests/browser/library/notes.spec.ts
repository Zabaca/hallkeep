// examples/app, filled by its own script, with the real program and a browser: what an app with customers
// must never get wrong. scripts/test-js builds the library and runs this.

import { type ChildProcess, execFile, execFileSync, spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import type { Browser, Page, TestInfo } from "@playwright/test";
import { Device } from "../device.ts";
import { test as base, expect, Hallkeep, listen, setUp } from "../hallkeep.ts";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const folder = `${root}examples/app`;

// Put in front of Notes by the test, which tells it when Hallkeep struggles: it still gives new tokens, and
// does not say who somebody is by now.
const STRUGGLES = `const real = globalThis.fetch;
let struggles = false;
globalThis.fetch = (url, init) =>
  struggles && String(url).endsWith("/oauth/userinfo") ? Promise.resolve(new Response("busy", { status: 503 })) : real(url, init);
process.on("SIGUSR2", () => {
  struggles = !struggles;
  console.log(struggles ? "struggles" : "well again");
});
`;

const freePort = () => execFileSync(`${root}scripts/free-ports`, ["1"], { encoding: "utf8" }).trim();

/** Its letters go to the mail server of the example, as in the demo. */
const test = base.extend<{ mailPort: string }>({
  mailPort: async ({ browser: _ }, use) => use(freePort()),
  hallkeep: async ({ mailPort }, use, info) => {
    const hallkeep = await Hallkeep.start({ HALLKEEP_MAIL_PORT: mailPort });
    await use(hallkeep);
    if (info.status !== info.expectedStatus) await writeFile(info.outputPath("program.txt"), await hallkeep.evidence());
    await hallkeep.stop();
  },
});

/** The mail server of the example, and what it printed. */
class Mail {
  said = "";
  private constructor(private readonly process: ChildProcess) {}

  static async start(port: string): Promise<Mail> {
    const child = spawn("bun", ["mail.ts", port], { cwd: folder, stdio: ["ignore", "pipe", "inherit"] });
    const mail = new Mail(child);
    child.stdout.on("data", (text) => {
      mail.said += text;
    });
    await expect.poll(() => mail.said).toContain("sent to nobody");
    return mail;
  }

  async linkFor(address: string): Promise<string> {
    const found = () => new RegExp(`A letter for ${address}\\n +(https?://\\S+)`).exec(this.said)?.[1] ?? "";
    await expect.poll(found).not.toBe("");
    return found();
  }

  async digitsFor(address: string): Promise<string> {
    const found = () => new RegExp(`A letter for ${address}\\n +(\\d{6})\\n`).exec(this.said)?.[1] ?? "";
    await expect.poll(found).not.toBe("");
    return found();
  }

  async stop() {
    this.process.kill("SIGTERM");
    await once(this.process, "exit");
  }
}

/** Notes as `examples/app/try` starts it, and the links that it prints. */
class Notes {
  private constructor(
    private readonly process: ChildProcess,
    readonly url: string,
    readonly settings: Record<string, string>,
    private readonly said: string,
  ) {}

  static async start(hallkeep: Hallkeep, mailPort: string, info: TestInfo): Promise<Notes> {
    const url = `http://127.0.0.1:${freePort()}`;
    const file = info.outputPath("notes.env");
    const database = new URL(process.env.HALLKEEP_TEST_DATABASE_URL as string);
    database.pathname = hallkeep.database.options.database;
    // Not in step with it: what stands in front of Hallkeep is in this process, and would wait too.
    const fill = ["fill.ts", hallkeep.address, `${root}target/debug/hallkeep`, url, file, mailPort];
    const env = { ...process.env, HALLKEEP_DATABASE_URL: database.href };
    const { stdout: said } = await promisify(execFile)("bun", fill, { cwd: folder, env, timeout: 60_000 });
    const lines = (await readFile(file, "utf8")).trim().split("\n");
    const settings = Object.fromEntries(lines.map((line) => line.split(/=(.*)/s).slice(0, 2)));

    const before = info.outputPath("struggles.ts");
    await writeFile(before, STRUGGLES);
    const child = spawn("bun", [`--env-file=${file}`, "--preload", before, "app.ts"], { cwd: folder, stdio: ["ignore", "pipe", "pipe"] });
    let wrong = "";
    child.stderr.on("data", (text) => {
      wrong += text;
    });
    await new Promise<void>((started, failed) => {
      child.stdout.on("data", (text) => `${text}`.includes("listening") && started());
      child.on("exit", (code) => failed(new Error(`Notes ended (${code}):\n${wrong}`)));
    });
    return new Notes(child, url, settings, said);
  }

  async stop() {
    this.process.kill("SIGTERM");
    await once(this.process, "exit");
  }

  /** Has Hallkeep struggle for Notes, or be well again. */
  async turn() {
    const said = once(this.process.stdout!, "data");
    this.process.kill("SIGUSR2");
    await said;
  }

  /** The links for a person, in the order of the customers. */
  linksOf(name: string): string[] {
    return [...this.said.matchAll(new RegExp(`  ${name}, .*\\n +(\\S+)`, "g"))].map((found) => found[1]!);
  }

  /** The access token of a sign-in of theirs, which the app itself shows to no browser. */
  async token(page: Page, hallkeep: Hallkeep, organization: string): Promise<string> {
    const { NOTES_CLIENT_ID: id = "", NOTES_CLIENT_SECRET: secret = "" } = this.settings;
    const verifier = randomBytes(32).toString("base64url");
    const back = `${this.url}/auth/callback`;
    const asks = new URLSearchParams({
      ...{ client_id: id, redirect_uri: back, response_type: "code", scope: "openid profile roles", organization },
      ...{ state: "test", code_challenge_method: "S256" },
      code_challenge: createHash("sha256").update(verifier).digest("base64url"),
    });
    const answer = await page.context().request.get(`${hallkeep.address}/oauth/authorize?${asks}`, { maxRedirects: 0 });
    const code = new URL(answer.headers().location ?? "").searchParams.get("code") ?? "";
    const tokens = await fetch(`${hallkeep.address}/oauth/token`, {
      method: "POST",
      headers: { authorization: `Basic ${btoa(`${id}:${secret}`)}` },
      body: new URLSearchParams({ grant_type: "authorization_code", code, redirect_uri: back, code_verifier: verifier }),
    });
    return (await tokens.json()).access_token;
  }
}

/** Somebody with a browser and a passkey of their own, who has just come in by a link. */
async function comesIn(browser: Browser, link: string): Promise<Page> {
  const page = await (await browser.newContext()).newPage();
  await Device.in(page.context(), page);
  await page.goto(link);
  if (link.includes("/recover/")) await page.getByRole("radio", { name: /^Remove it/ }).check();
  await page.getByRole("button", { name: /^Make your passkey/ }).click();
  await expect(page).not.toHaveURL(link);
  return page;
}

/** Sends what a form of Notes would, whether or not the page has one, with the cookies of the browser. */
async function sends(page: Page, path: string, form: Record<string, string> = {}, site = "same-origin"): Promise<number> {
  const headers = { "sec-fetch-site": site };
  const url = new URL(path, page.url()).href;
  return (await page.context().request.post(url, { form, headers, maxRedirects: 0 })).status();
}

const text = (page: Page) => page.getByLabel("A new note");
const keep = (page: Page) => page.getByRole("button", { name: "Keep it" });
const remove = (page: Page) => page.getByRole("button", { name: /^Remove the note/ });

test("Notes keeps two customers apart, and does what each role may", async ({ hallkeep, mailPort, page, device: _, browser }, info) => {
  await setUp(hallkeep, page);
  const notes = await Notes.start(hallkeep, mailPort, info);
  try {
    // One Ana with one passkey, at both.
    const [atLakeside = "", atHarbor = ""] = notes.linksOf("Ana Duarte");
    const ana = await comesIn(browser, atLakeside);
    await ana.goto(atHarbor);
    await ana.getByRole("button", { name: "Join as Ana Duarte" }).click();
    await expect(ana).not.toHaveURL(atHarbor);

    await ana.goto(notes.url);
    await ana.getByRole("link", { name: "Sign in" }).click();
    await ana.getByRole("link", { name: "Open it in Lakeside Bakery" }).click();
    await expect(ana.getByRole("heading", { name: "Notes of Lakeside Bakery" })).toBeVisible();
    const lakeside = new URL(ana.url()).pathname;
    await text(ana).fill("The oven is <b>off</b> on Friday");
    await keep(ana).click();
    await expect(ana.getByText("The oven is <b>off</b> on Friday")).toBeVisible();
    await expect(ana.getByText("it counts 1 here")).toBeVisible();
    expect((await ana.locator("body").innerHTML()).toLowerCase()).not.toContain("<b>off");
    const note = (await ana.locator("li form").getAttribute("action")) ?? "";

    expect(await sends(ana, lakeside, { text: "From elsewhere" }, "same-site")).toBe(404);

    const unread = { data: "{}", headers: { "sec-fetch-site": "same-origin", "content-type": "application/json" } };
    expect((await ana.context().request.post(`${notes.url}${lakeside}`, unread)).status()).toBe(400);
    const file = { multipart: { text: { name: "a.txt", mimeType: "text/plain", buffer: Buffer.from("a") } }, headers: { "sec-fetch-site": "same-origin" } };
    expect((await ana.context().request.post(`${notes.url}${lakeside}`, file)).status()).toBe(400);
    for (const path of ["/", lakeside]) expect((await ana.context().request.head(`${notes.url}${path}`)).status()).toBe(200);

    // What was typed is not lost when it cannot be kept.
    await text(ana).evaluate((field) => field.removeAttribute("maxlength"));
    // A page that answers a form, which stays open until she is signed out.
    const answered = await ana.context().newPage();
    await answered.goto(`${notes.url}${lakeside}`);
    await text(answered).fill("   ");
    await keep(answered).click();
    await expect(answered.getByText("Write something first.")).toBeVisible();
    await text(ana).fill("x".repeat(1001));
    await keep(ana).click();
    await expect(ana.getByRole("alert")).toContainText("1000 letters at most");
    await expect(text(ana)).toHaveValue("x".repeat(1001));

    // Another tab, where she goes over to the other customer and is no editor.
    const old = await ana.context().newPage();
    await old.goto(`${notes.url}${lakeside}`);
    await expect(old.getByText("The oven is")).toBeVisible();
    await ana.goto(`${notes.url}${lakeside}`);
    await ana.getByRole("button", { name: "Change organization" }).click();
    await ana.getByRole("link", { name: "Open it in Harbor Books" }).click();
    await expect(ana.getByRole("heading", { name: "Notes of Harbor Books" })).toBeVisible();
    const harbor = new URL(ana.url()).pathname;
    expect(harbor).not.toBe(lakeside);
    await expect(ana.getByText("There are no notes here yet.")).toBeVisible();
    await expect(keep(ana)).toHaveCount(0);
    expect(await sends(ana, harbor, { text: "Sent anyway" })).toBe(403);
    expect(await sends(ana, `${harbor}/any/remove`)).toBe(403);

    // The tab that was left at the first is turned away, and nothing of its form is kept at either.
    await text(old).fill("Meant for the bakery");
    await keep(old).click();
    const over = old.getByRole("button", { name: "Go to the other organization" });
    await expect(over).toBeVisible();
    await ana.reload();
    await expect(ana.getByText("There are no notes here yet.")).toBeVisible();
    await over.click();
    await expect(old.getByRole("heading", { name: "Notes of Lakeside Bakery" })).toBeVisible();
    await expect(old.locator("li")).toHaveCount(1);
    await old.close();

    // Somebody who writes at the other customer reaches nothing of this one, by either address.
    const theo = await comesIn(browser, notes.linksOf("Theo Lind")[0]!);
    await theo.goto(notes.url);
    await theo.getByRole("link", { name: "Sign in" }).click();
    await expect(theo.getByRole("heading", { name: "Notes of Harbor Books" })).toBeVisible();
    const id = note.split("/").at(-2);
    expect(await sends(theo, `${harbor}/${id}/remove`)).toBe(404);
    expect(await sends(theo, note)).toBe(409);
    expect((await theo.goto(`${notes.url}${lakeside}`))?.status()).toBe(409);
    await expect(theo.getByText("The oven is")).toHaveCount(0);

    // The API goes by the token's organization, and by the role that Hallkeep says now.
    const api = async (method: string, path: string, token: string) => {
      const headers = { authorization: `Bearer ${token}`, "content-type": "application/json" };
      const body = method === "POST" ? JSON.stringify({ text: "By the API </script>" }) : null;
      return (await fetch(`${notes.url}/api${path}`, { method, headers, body })).status;
    };
    const customers = await hallkeep.database`SELECT id, name, title FROM organizations`;
    const customer = (title: string) => customers.find((one) => one.title === title) as unknown as { id: string; name: string };
    const baker = await notes.token(ana, hallkeep, customer("Lakeside Bakery").id);
    const seller = await notes.token(ana, hallkeep, customer("Harbor Books").id);
    expect(await api("GET", lakeside, "nothing")).toBe(401);
    expect(await api("GET", lakeside, baker)).toBe(200);
    expect(await api("POST", lakeside, baker)).toBe(201);
    expect(await api("GET", harbor, baker)).toBe(409);
    expect(await api("POST", harbor, baker)).toBe(409);
    expect(await api("GET", harbor, seller)).toBe(200);
    expect(await api("POST", harbor, seller)).toBe(403);

    // The bakery takes the role from her and leaves her the app. What cannot be undone asks at once, and
    // from then on the page knows it too.
    await ana.goto(`${notes.url}${lakeside}`);
    await expect(remove(ana)).toHaveCount(2);
    await expect(ana.getByRole("button", { name: "Remove the note: The oven is" })).toHaveCount(1);
    hallkeep.manage(customer("Lakeside Bakery").name);
    await hallkeep.agentsWaitForNobody();
    hallkeep.run("group", "remove-member", "editors", "--person", "ana@example.com");
    await remove(ana).last().click();
    await expect(ana.getByRole("heading", { name: "You read the notes here" })).toBeVisible();
    await ana.getByRole("link", { name: "Back to the notes" }).click();
    await expect(ana.getByText("The oven is")).toBeVisible();
    await expect(keep(ana)).toHaveCount(0);
    expect(await sends(ana, lakeside, { text: "Sent anyway" })).toBe(403);
    expect(await api("POST", lakeside, baker)).toBe(403);
    await expect(ana.locator("li")).toHaveCount(2);

    // The page with React is of one customer. When somebody comes back to it after going over in another tab,
    // it is covered, and what they typed is there again once they are back.
    const complaints: string[] = [];
    const tab = await ana.context().newPage();
    listen(tab, complaints);
    const comesBack = () => tab.evaluate(() => window.dispatchEvent(new Event("focus")));
    const goesTo = async (title: string) => {
      await ana.goto(notes.url);
      await ana.getByRole("button", { name: "Change organization" }).click();
      await ana.getByRole("link", { name: `Open it in ${title}` }).click();
      await expect(ana.getByRole("heading", { name: `Notes of ${title}` })).toBeVisible();
    };
    await tab.goto(`${notes.url}${lakeside}`);
    await tab.getByRole("link", { name: "Search them" }).click();
    await tab.getByLabel("Words in a note").fill("OVEN");
    await expect(tab.getByRole("status")).toHaveText("1 note");
    await expect(tab.getByText("The oven is <b>off</b> on Friday")).toBeVisible();
    await expect(tab.getByRole("link", { name: "Back to the notes" })).toBeVisible();
    // The pages without React leave what somebody typed when it is still them, wherever they are.
    const seenAgain = (page: Page) => page.evaluate(() => void document.dispatchEvent(new Event("visibilitychange")));
    const plain = await ana.context().newPage();
    await plain.goto(`${notes.url}${lakeside}`);
    await plain.evaluate(() => document.body.append("Typed by Ana"));
    await goesTo("Harbor Books");
    const asked = plain.waitForResponse("**/auth/me");
    await seenAgain(plain);
    await (await asked).finished();
    await expect(plain.getByText("Typed by Ana")).toBeVisible();
    await comesBack();
    await expect(tab.getByRole("alert")).toContainText("This page is of Lakeside Bakery.");
    await expect(tab.getByRole("main").getByRole("heading", { name: "You are at Harbor Books" })).toBeFocused();
    await expect(tab.getByText("The oven is")).toBeHidden();
    // What is under the cover is not told of the other customer.
    await expect(tab.locator("h1", { hasText: "Search" })).toHaveText("Search the notes of Lakeside Bakery");
    await goesTo("Lakeside Bakery");
    await comesBack();
    await expect(tab.getByRole("alert")).toHaveCount(0);
    await expect(tab.getByText("The oven is")).toBeVisible();
    await expect(tab.getByLabel("Words in a note")).toHaveValue("OVEN");
    await goesTo("Harbor Books");
    await comesBack();
    await tab.getByRole("button", { name: "Go back to Lakeside Bakery" }).click();
    await expect(tab.getByRole("heading", { name: "Search the notes of Lakeside Bakery" })).toBeVisible();

    // Theo loses his while Hallkeep struggles: nothing is done, no page has the old role, and once it is well
    // again he reads.
    await theo.goto(`${notes.url}${harbor}`);
    await text(theo).fill("New shelves on Monday");
    await keep(theo).click();
    await expect(remove(theo)).toHaveCount(1);
    hallkeep.manage(customer("Harbor Books").name);
    hallkeep.run("group", "remove-member", "editors", "--person", "theo@example.com");
    await notes.turn();
    await remove(theo).click();
    await expect(theo.getByText("Hallkeep did not answer as it should")).toBeVisible();
    for (let visit = 0; visit < 2; visit++) expect((await theo.goto(`${notes.url}${harbor}`))?.status()).toBe(503);
    expect(await sends(theo, harbor, { text: "Sent meanwhile" })).toBe(503);
    await notes.turn();
    await theo.goto(`${notes.url}${harbor}`);
    await expect(theo.locator("li")).toHaveCount(1);
    await expect(theo.getByText("New shelves on Monday")).toBeVisible();
    await expect(keep(theo)).toHaveCount(0);

    // Signed out in Hallkeep, she is out of Notes.
    const shownBack = await ana.context().newPage();
    await plain.goto(notes.url);
    await shownBack.goto(notes.url);
    for (const page of [plain, shownBack]) await expect(page.getByRole("heading", { name: "Notes of Lakeside Bakery" })).toBeVisible();
    await ana.goto(`${hallkeep.address}/apps`);
    await ana.getByRole("button", { name: "Sign out" }).click();
    await expect
      .poll(async () => {
        await ana.goto(notes.url);
        return ana.getByRole("link", { name: "Sign in" }).count();
      })
      .toBe(1);
    // And nothing is left of the page that she had open.
    await comesBack();
    await expect(tab.getByRole("alert")).toContainText("You are signed out");
    await expect(tab.getByText("The oven is")).toHaveCount(0);
    // Nor of those without React: on coming back to the tab, and with the button Back, which sends this event
    // in a browser that kept the page.
    await seenAgain(plain);
    await shownBack.evaluate(() => void window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true })));
    for (const page of [plain, shownBack]) await expect(page.getByRole("button", { name: "Use your passkey" })).toBeVisible();
    // And the form is not sent a second time by it, as whoever is there now.
    const sent: string[] = [];
    answered.on("request", (request) => void (request.method() === "POST" && sent.push(request.url())));
    await seenAgain(answered);
    await expect(answered.getByText("Write something first.")).toHaveCount(0);
    expect(sent).toEqual([]);
    // An address of one customer leads back to that one, and Hallkeep does not ask which.
    await ana.goto(`${notes.url}${harbor}`);
    await ana.getByRole("button", { name: "Use your passkey" }).click();
    await expect(ana.getByRole("heading", { name: "Notes of Harbor Books" })).toBeVisible();
    expect(complaints).toEqual([]);
    // And Theo out of Hallkeep, by signing out in Notes.
    await theo.goto(notes.url);
    await theo.getByRole("button", { name: "Sign out" }).click();
    await expect(theo.getByRole("link", { name: "Sign in" })).toBeVisible();
    await theo.goto(`${hallkeep.address}/apps`);
    await expect(theo.getByRole("button", { name: "Use your passkey" })).toBeVisible();

    // Whoever loses Notes altogether, and presses before Notes has heard of it, is asked to sign in, and not
    // told that they read.
    hallkeep.run("group", "add-member", "editors", "--person", "theo@example.com");
    await theo.goto(notes.url);
    await theo.getByRole("link", { name: "Sign in" }).click();
    await theo.getByRole("button", { name: "Use your passkey" }).click();
    await expect(remove(theo)).toHaveCount(1);
    await hallkeep.database`UPDATE oidc_connections SET tell_sign_out_address = NULL`;
    for (const group of ["staff", "editors"]) hallkeep.run("group", "remove-member", group, "--person", "theo@example.com");
    // He has it by himself too, since he came in as the owner of a customer of Notes.
    const his = JSON.parse(hallkeep.run("access", "list", "--person", "theo@example.com", "--json"));
    for (const { id } of his.items) hallkeep.run("access", "remove", id);
    await remove(theo).click();
    await expect(theo).toHaveURL((url) => url.origin === hallkeep.address);
  } finally {
    await notes.stop();
  }
});

test("whoever writes notes invites a colleague, who only reads", async ({ hallkeep, mailPort, page, device: _, browser }, info) => {
  await setUp(hallkeep, page);
  const notes = await Notes.start(hallkeep, mailPort, info);
  const mail = await Mail.start(mailPort);
  try {
    const customers = await hallkeep.database`SELECT id, name, title FROM organizations`;
    const customer = (title: string) => customers.find((one) => one.title === title) as unknown as { id: string; name: string };
    const [lakeside, harbor] = [customer("Lakeside Bakery"), customer("Harbor Books")];
    const colleagues = (of: { id: string }) => `/o/${of.id}/colleagues`;
    const invited = async () => (await hallkeep.database`SELECT organization_id FROM invitations WHERE address IN ('mina@example.com', 'x@example.com')`).map((one) => one.organization_id);

    const [atLakeside = "", atHarbor = ""] = notes.linksOf("Ana Duarte");
    const ana = await comesIn(browser, atLakeside);
    await ana.goto(atHarbor);
    await ana.getByRole("button", { name: "Join as Ana Duarte" }).click();
    await expect(ana).not.toHaveURL(atHarbor);
    await ana.goto(`${notes.url}/o/${lakeside.id}/notes`);
    await expect(ana.getByRole("heading", { name: "Notes of Lakeside Bakery" })).toBeVisible();

    const field = (page: Page) => page.getByLabel("The email address of somebody who is to read the notes here");
    const press = (page: Page) => page.getByRole("button", { name: "Invite them" }).click();
    await field(ana).evaluate((one: HTMLInputElement) => {
      one.type = "text";
    });
    await field(ana).fill("mina at example");
    await press(ana);
    await expect(ana.getByRole("alert")).toContainText("no email address");
    await expect(field(ana)).toHaveValue("mina at example");

    await field(ana).fill("mina@example.com");
    await press(ana);
    await expect(ana.getByRole("heading", { name: "They can read the notes here" })).toBeVisible();
    await expect(ana.getByText("If mina@example.com is new at Lakeside Bakery, a letter with a link is on its way")).toBeVisible();
    // The link is hers alone: Notes is not given it, and shows only whom it went to.
    expect(await ana.content()).not.toContain("/invitation/");

    const link = await mail.linkFor("mina@example.com");
    const mina = await (await browser.newContext()).newPage();
    await Device.in(mina.context(), mina);
    await mina.goto(link);
    await mina.getByLabel("Your name").fill("Mina Okafor");
    await mina.getByRole("button", { name: /^Make your passkey/ }).click();
    await expect(mina).not.toHaveURL(link);
    await mina.goto(`${notes.url}/o/${lakeside.id}/notes`);
    await expect(mina.getByText("Mina Okafor, who reads the notes here")).toBeVisible();
    await expect(keep(mina)).toHaveCount(0);
    await expect(field(mina)).toHaveCount(0);
    expect(await sends(mina, colleagues(lakeside), { address: "x@example.com" })).toBe(403);

    // The other customer is out of reach for an editor of this one, and for whoever only reads there.
    expect(await sends(ana, colleagues(harbor), { address: "x@example.com" })).toBe(409);
    expect(await sends(ana, colleagues(lakeside), { address: "x@example.com" }, "same-site")).toBe(404);
    expect(await invited()).toEqual([lakeside.id]);

    // What an admin there takes away, Notes does not give back.
    const june = await comesIn(browser, notes.linksOf("June Abara")[0]!);
    hallkeep.manage(lakeside.name);
    await hallkeep.agentsWaitForNobody();
    hallkeep.run("person", "end", "mina@example.com", "--yes");
    await ana.goto(`${notes.url}/o/${lakeside.id}/notes`);
    await field(ana).fill("mina@example.com");
    await press(ana);
    await expect(ana.getByRole("alert")).toContainText("Only an admin of your organization can let them in.");

    // The way to their own pages, for whoever is an admin there.
    await june.goto(`${notes.url}/o/${lakeside.id}/notes`);
    await june.getByRole("link", { name: "who belongs to it, and who writes" }).click();
    await expect(june).toHaveURL(`${hallkeep.address}/console/${lakeside.id}/people`);
    await expect(june.getByRole("button", { name: /Ana Duarte/ })).toBeVisible();

    // No page, and nothing that Notes prints for a browser, has its key.
    for (const path of ["/", `/o/${lakeside.id}/notes`, `/o/${lakeside.id}/search`, "/search.js", "/back.js"]) {
      const answer = await ana.context().request.get(`${notes.url}${path}`);
      expect(await answer.text()).not.toContain(notes.settings.NOTES_KEY);
    }
    expect(notes.settings.NOTES_KEY).toMatch(/^hk_key_/);

    // A role that was taken away a moment ago invites nobody any more.
    await ana.goto(`${notes.url}/o/${lakeside.id}/notes`);
    hallkeep.run("group", "remove-member", "editors", "--person", "ana@example.com");
    await field(ana).fill("x@example.com");
    await press(ana);
    await expect(ana.getByRole("heading", { name: "You read the notes here" })).toBeVisible();
    expect(await invited()).toEqual([lakeside.id]);
  } finally {
    await mail.stop();
    await notes.stop();
  }
});

test("whoever signs up has an organization of their own, and nothing of another", async ({ hallkeep, mailPort, page, device: _, browser }, info) => {
  await setUp(hallkeep, page);
  const notes = await Notes.start(hallkeep, mailPort, info);
  const mail = await Mail.start(mailPort);
  /** Signs up from the first page of Notes, up to being back in it. */
  const signsUp = async (name: string, address: string, organization: string): Promise<Page> => {
    const tab = await (await browser.newContext()).newPage();
    await Device.in(tab.context(), tab);
    await tab.goto(notes.url);
    await tab.getByRole("link", { name: "Sign up" }).click();
    await tab.getByLabel("Your email address").fill(address);
    await tab.keyboard.press("Enter");
    await tab.getByLabel("The six digits").fill(await mail.digitsFor(address));
    await tab.keyboard.press("Enter");
    await expect(tab.getByText("By signing up you agree to the terms of Northwind Dental")).toBeVisible();
    await expect(tab.getByRole("link", { name: "Terms" })).toHaveAttribute("href", "https://example.com/terms");
    await tab.getByLabel("Your name").fill(name);
    await tab.getByLabel("What your organization is called").fill(organization);
    await tab.getByRole("button", { name: "Sign up with a passkey" }).click();
    await expect(tab.getByRole("heading", { name: `Notes of ${organization}` })).toBeVisible();
    return tab;
  };
  try {
    // Called as a customer that is there already, which makes it no other than a new one.
    const sam = await signsUp("Sam Ito", "sam@example.com", "Lakeside Bakery");
    const own = new URL(sam.url()).pathname;
    const lakesides = await hallkeep.database`SELECT id FROM organizations WHERE title = 'Lakeside Bakery'`;
    expect(lakesides).toHaveLength(2);
    const other = lakesides.map((one) => `/o/${one.id}/notes`).find((path) => path !== own)!;
    expect((await sam.context().request.get(`${notes.url}${other}`)).status()).toBe(409);
    expect(await sends(sam, other, { text: "x" })).toBe(409);
    const kept = await hallkeep.database`SELECT terms_address FROM agreements`;
    expect(kept.map((one) => one.terms_address)).toEqual(["https://example.com/terms"]);

    // They own it and only read, until they say that they are more.
    await expect(sam.getByText("Sam Ito, who reads the notes here")).toBeVisible();
    await expect(keep(sam)).toHaveCount(0);
    expect(await sends(sam, own, { text: "x" })).toBe(403);
    await sam.getByRole("link", { name: "in its pages at Hallkeep" }).click();
    await sam.getByRole("button", { name: /Notes/ }).click();
    await sam.getByRole("radio", { name: "Editor" }).check();
    await sam.getByLabel("Let someone in").fill("Sam");
    await sam.getByRole("button", { name: "Let in as Editor" }).click();
    await expect(sam.getByRole("list", { name: "Who can use it", exact: true })).toContainText("as Editor");
    // The sign-in that they have does not know of it yet: the link asks Hallkeep.
    await sam.goto(`${notes.url}${own}`);
    await sam.getByRole("link", { name: "open Notes again" }).click();
    await expect(sam.getByText("Sam Ito, who writes and removes notes here")).toBeVisible();
    await text(sam).fill("Flour comes on Monday");
    await keep(sam).click();
    await expect(sam.getByText("Flour comes on Monday")).toBeVisible();

    // Notes invites here too, and whoever signs up next has nothing of this.
    await sam.getByLabel("The email address of somebody who is to read the notes here").fill("mina@example.com");
    await sam.getByRole("button", { name: "Invite them" }).click();
    await expect(sam.getByRole("heading", { name: "They can read the notes here" })).toBeVisible();
    const kim = await signsUp("Kim Lee", "kim@example.com", "Hillside Garage");
    await expect(kim.getByText("There are no notes here yet.")).toBeVisible();
    expect((await kim.context().request.get(`${notes.url}${own}`)).status()).toBe(409);
  } finally {
    await mail.stop();
    await notes.stop();
  }
});
