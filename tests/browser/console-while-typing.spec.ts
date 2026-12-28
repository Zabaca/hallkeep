// An answer that comes while somebody types takes nothing of it away, neither what stands in the field nor
// the cursor. Of a password nobody would see that half of it is gone.

import type { Page, Route } from "@playwright/test";
import { beside, northwind } from "./console.ts";
import { expect, type Hallkeep, test } from "./hallkeep.ts";

const PASSWORD = "seven green boats";
const MOVED = "The mail server was changed meanwhile. Look at it, then type the password again.";

const password = (page: Page) => page.getByLabel("Password of that login");
const sender = (page: Page) => page.getByLabel("Which address do letters come from?");
const save = (page: Page) => page.getByRole("button", { name: "Save" });

/** Holds each change of what `address` names until the function that comes back is called. */
async function holds(page: Page, address: string | RegExp, method = "PATCH") {
  let go = () => {};
  const held = new Promise<void>((done) => {
    go = done;
  });
  const bodies: Record<string, unknown>[] = [];
  await page.route(address, async (route: Route) => {
    if (route.request().method() === method) {
      bodies.push(route.request().postDataJSON());
      await held;
    }
    await route.fallback();
  });
  return { go, bodies };
}

/** The form of the mail server, with one that takes a login. */
async function mail(page: Page, hallkeep: Hallkeep) {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings?open=setting.mail`);
  await page.getByLabel("Which mail server?").fill("smtp.example.com");
  await sender(page).fill("login@example.com");
  await page.getByLabel("What does it know Hallkeep by?").fill("hallkeep");
}

for (const before of ["", "the one before"]) {
  test(`a password that is typed while a save is under way stays whole, after ${before === "" ? "none" : "another"}`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
    await mail(page, hallkeep);
    await password(page).fill("a first password");
    await save(page).click();
    await expect(password(page)).toHaveValue("");
    await page.getByLabel("Name they come from").fill("Front desk");
    if (before !== "") await password(page).fill(before);
    const { go, bodies } = await holds(page, "**/organizations/*/mail");
    await save(page).click();
    await expect.poll(() => bodies.length).toBe(1);

    await password(page).selectText();
    await page.keyboard.type("seven gre");
    go();
    await expect(save(page)).toBeEnabled();
    await expect(page.getByText("Not saved yet")).toBeVisible();
    await page.keyboard.type("en boats");
    await expect(password(page)).toHaveValue(PASSWORD);
    await save(page).click();
    await expect(password(page)).toHaveValue("");
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    const sent = bodies.map((body) => body["password"]);
    expect(sent).toEqual([before === "" ? undefined : before, PASSWORD]);
  });
}

test("a password that is typed while somebody else changes the server is not saved, whole or half", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await mail(page, hallkeep);
  await password(page).fill("a first password");
  await save(page).click();
  await expect(password(page)).toHaveValue("");
  const { go, bodies } = await holds(page, "**/organizations/*/mail");
  await password(page).focus();
  await page.keyboard.type("seven gre");
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/mail`;
  const headers = { origin: hallkeep.address };
  const version = (await page.request.get(at, { headers })).headers()["etag"] ?? "";
  const changed = await page.request.patch(at, {
    headers: { ...headers, "if-match": version },
    data: { sender: "post@example.com" },
  });
  expect(changed.ok(), await changed.text()).toBe(true);
  await expect(async () => {
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(sender(page)).toHaveValue("post@example.com", { timeout: 500 });
  }).toPass();
  // They are told at once, and what they type is not cut in two.
  await expect(beside(page)).toContainText(MOVED);
  await page.keyboard.type("en boats");
  await expect(password(page)).toHaveValue(PASSWORD);
  await page.keyboard.press("Enter");
  await expect(password(page)).toHaveValue("");
  await expect(password(page)).toBeFocused();
  await expect(beside(page)).toContainText(MOVED);
  expect(bodies).toEqual([]);

  go();
  await page.keyboard.type(PASSWORD);
  await page.keyboard.press("Enter");
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  expect(bodies).toEqual([{ password: PASSWORD }]);
});

test("an answer leaves whoever looks for something in the line that finds", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/settings?open=setting.agents`);
  await beside(page).getByText("Advanced").click();
  await page.getByRole("checkbox", { name: /Risky changes by agents/ }).uncheck();
  const { go, bodies } = await holds(page, /\/organizations\/[^/]+$/);
  await save(page).click();
  await expect.poll(() => bodies.length).toBe(1);
  const line = page.getByRole("combobox");
  await line.click();
  await page.keyboard.type("jon");
  go();
  await expect(beside(page)).toContainText("nobody is asked first");
  // Nothing is folded away any more once it is saved.
  await expect(beside(page).getByText("Advanced")).toHaveCount(0);
  await page.keyboard.type("as");
  await expect(line).toHaveValue("jonas");
  await expect(line).toBeFocused();
});

test("a role that is chosen while another is given stays chosen", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  await page.goto(`${home}/people?open=person.${people.get("Ana Duarte")}`);
  await beside(page).getByText("Advanced").click();
  const role = page.getByLabel("Give a role");
  const { go, bodies } = await holds(page, "**/people/*/roles", "POST");
  await role.selectOption("admin");
  await page.getByRole("button", { name: "Give the admin role" }).click();
  await expect.poll(() => bodies.length).toBe(1);
  await role.selectOption("owner");
  go();
  await expect(role.getByRole("option", { name: "Admin", exact: true })).toHaveCount(0);
  await expect(role).toHaveValue("owner");
});
