// The sum before a sign-up, by the script that the crate ships, under the policy that the sign-in pages have. The
// page is crates/sign-up/examples/page.rs, since nothing in the program asks for a sum yet.

import { type ChildProcess, spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { type Page, expect, test } from "@playwright/test";

let program: ChildProcess;
let home: string;

test.beforeAll(async () => {
  const target = process.env.CARGO_TARGET_DIR ?? fileURLToPath(new URL("../../target", import.meta.url));
  program = spawn(`${target}/debug/examples/page`, { stdio: ["ignore", "pipe", "inherit"] });
  home = await new Promise((is, fails) => {
    program.once("error", fails);
    program.once("exit", (code) => fails(new Error(`The page ended with ${code}.`)));
    if (program.stdout) createInterface(program.stdout).once("line", is);
  });
});

test.afterAll(() => {
  program.kill();
});

const address = (page: Page) => page.getByLabel("Email address");
const go = (page: Page) => page.getByRole("button", { name: "Continue", exact: true });
const without = (page: Page) => page.getByRole("button", { name: "Continue without it" });

test("the sum is worked out while somebody types, and is good once", async ({ page }) => {
  const asked: string[] = [];
  page.on("request", (request) => asked.push(new URL(request.url()).pathname));
  await page.goto(home);
  await expect(without(page)).toBeHidden();
  // Looking at the page asks for nothing.
  expect(asked).not.toContain("/sum");
  await address(page).fill("mary.smith@example.com");
  await expect(page.locator("[name=answer]")).toHaveValue(/^[0-9a-f]{32}$/);
  const [sum, answer] = await Promise.all(
    ["sum", "answer"].map((name) => page.locator(`[name=${name}]`).inputValue()),
  );
  await go(page).press("Enter");
  await expect(page.locator("body")).toHaveText("worked out: mary.smith@example.com");
  expect(asked.filter((path) => path === "/sum")).toHaveLength(1);

  const again = await page.request.post(`${home}/sent`, { form: { address: "x@example.com", sum, answer } });
  expect(await again.text()).toMatch(/^sum_spent: /);
});

test("whoever is quicker than the sum waits, is told so, and sends one form", async ({ page }) => {
  let goOn = () => {};
  const held = new Promise<void>((is) => {
    goOn = is;
  });
  await page.route("**/sum", async (route) => {
    await held;
    await route.continue();
  });
  let sent = 0;
  page.on("request", (request) => {
    if (request.method() === "POST") sent += 1;
  });
  await page.goto(home);
  await address(page).fill("mary.smith@example.com");
  await address(page).press("Enter");
  await expect(page.getByRole("status")).toHaveText(/^One moment/);
  await address(page).press("Enter");
  goOn();
  await expect(page.locator("body")).toHaveText("worked out: mary.smith@example.com");
  expect(sent).toBe(1);
});

test("a sum that is nearly over is not sent, and another is worked out", async ({ page }) => {
  let asked = 0;
  await page.route("**/sum", async (route) => {
    const answer = await route.fetch();
    asked += 1;
    // The first is over by the time that it is there.
    const good_for = asked === 1 ? 0 : 300;
    await route.fulfill({ response: answer, json: { ...(await answer.json()), good_for } });
  });
  await page.goto(home);
  await address(page).fill("mary.smith@example.com");
  await expect(page.locator("[name=answer]")).toHaveValue(/./);
  await go(page).press("Enter");
  await expect(page.locator("body")).toHaveText("worked out: mary.smith@example.com");
  expect(asked).toBe(2);
});

test("whoever comes back to a page has a sum of their own again", async ({ page }) => {
  await page.goto(home);
  for (const name of ["mary", "john"]) {
    await address(page).fill(`${name}@example.com`);
    await go(page).press("Enter");
    await expect(page.locator("body")).toHaveText(`worked out: ${name}@example.com`);
    await page.goBack();
  }
});

for (const [what, breaks] of [
  ["no sum is to be had", (page: Page) => page.route("**/sum", (route) => route.abort())],
  [
    "the browser has no cryptography",
    (page: Page) =>
      page.addInitScript(() => Object.defineProperty(crypto, "subtle", { value: undefined })),
  ],
] as const) {
  test(`there is a way on when ${what}`, async ({ page }) => {
    await breaks(page);
    await page.goto(home);
    await address(page).fill("mary.smith@example.com");
    await go(page).press("Enter");
    await without(page).press("Enter");
    await expect(page.locator("body")).toHaveText("without a sum: mary.smith@example.com");
  });
}

test("there is a way on without script", async ({ browser }) => {
  const page = await browser.newPage({ javaScriptEnabled: false });
  await page.goto(home);
  await address(page).fill("mary.smith@example.com");
  await without(page).press("Enter");
  await expect(page.locator("body")).toHaveText("without a sum: mary.smith@example.com");
  await page.close();
});
