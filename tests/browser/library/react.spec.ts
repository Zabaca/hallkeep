// When the page asks who is there, and what it makes of the answer. The app is made up, and answers as each
// test says; notes.spec.ts has the real one.

import { readFile } from "node:fs/promises";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { expect, type Page, test } from "@playwright/test";

// scripts/test-js puts it together, from packages/js/test/app/page.tsx.
const made = new URL("../../../packages/js/test/app/made/page.js", import.meta.url);

const visitor = (name: string) => ({ person: { sub: `person-${name}`, name }, organization: { id: "one", name: "lakeside-bakery", title: "Lakeside Bakery" }, roles: [] });
const said = (who: string | null) => JSON.stringify({ visitor: who && visitor(who), named: [], base: "/auth" });

let server: Server;
let url: string;
/** Who is signed in, and what `/auth/me` answers; a question that finds null there waits. */
let who: string | null;
let answer: string | null;
let waiting: ((body: string) => void)[];

test.beforeAll(async () => {
  const script = await readFile(made);
  server = createServer(async (request, response) => {
    if (request.url === "/page.js") return void response.setHeader("content-type", "text/javascript").end(script);
    if (request.url === "/auth/me") {
      const body = answer ?? (await new Promise<string>((is) => waiting.push(is)));
      return void response.setHeader("content-type", "application/json").end(body);
    }
    response.setHeader("content-type", "text/html");
    if (request.url === "/elsewhere") return void response.end("<!doctype html><title>Elsewhere</title><p>Elsewhere");
    // Without `no-store`, which is what the README asks for: a browser shows it again from what it kept.
    response.end(`<!doctype html><title>Page</title><div id="page"></div><script type="application/json" id="given">${said(who)}</script><script type="module" src="/page.js"></script>`);
  });
  await new Promise<void>((listens) => server.listen(0, "127.0.0.1", listens));
  url = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(() => {
  server.closeAllConnections();
  server.close();
});
test.beforeEach(async ({ page }) => {
  [who, answer, waiting] = ["Ana", said("Ana"), []];
  await page.goto(url);
  await expect(page.getByText("Kept for Ana")).toBeVisible();
});

const isCovered = async (page: Page) => {
  await expect(page.getByRole("heading", { name: "You are signed out" })).toBeVisible();
  await expect(page.getByText("Kept for Ana")).toHaveCount(0);
};
const comesBack = (page: Page) => page.evaluate(() => void window.dispatchEvent(new Event("focus")));

test("the way back in the browser asks, for a page that was read again from what it kept", async ({ page }) => {
  await page.goto(`${url}/elsewhere`);
  [who, answer] = [null, said(null)];
  await page.goBack();
  await isCovered(page);
});

test("and for one that was kept whole", async ({ page }) => {
  answer = said(null);
  await page.evaluate(() => void window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true })));
  await isCovered(page);
});

test("the newest question counts, while an older one hangs", async ({ page }) => {
  answer = null;
  await comesBack(page);
  await expect.poll(() => waiting.length).toBe(1);
  answer = said(null);
  await comesBack(page);
  await isCovered(page);
  waiting[0]!(said("Ana"));
  await page.waitForTimeout(200);
  await isCovered(page);
});

test("an answer that is not the app's covers nothing", async ({ page }) => {
  for (const other of ["{}", "null", "[]", '{"visitor":null}', '{"visitor":{},"named":[]}', "<html>Sign in to the network"]) {
    answer = other;
    const asked = page.waitForResponse("**/auth/me");
    await comesBack(page);
    await (await asked).finished();
    await page.waitForTimeout(50);
    await expect(page.getByText("Kept for Ana"), other).toBeVisible();
  }
  answer = said("Theo");
  await comesBack(page);
  await expect(page.getByRole("heading", { name: "Somebody else is signed in now, at Lakeside Bakery" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Go on at Lakeside Bakery" })).toBeFocused();
});
