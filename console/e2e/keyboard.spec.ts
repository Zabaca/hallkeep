// Every part, worked with the keyboard alone.
import type { Locator, Page } from "@playwright/test";
import { expect, test, visit } from "./kit.ts";

/** Tabs until the wanted thing has the focus, which proves the keyboard can reach it. */
const tabTo = async (page: Page, target: Locator, limit = 200) => {
  for (let i = 0; i < limit; i += 1) {
    if (await target.evaluate((el) => el === document.activeElement)) return;
    await page.keyboard.press("Tab");
  }
  throw new Error(`Tab never reached ${target}`);
};

/** Starts just before the part, so that the walk to it is short. */
const at = async (page: Page, part: string) => {
  await page.locator(`#${part}-title`).evaluate((el) => {
    el.setAttribute("tabindex", "-1");
    (el as HTMLElement).focus();
  });
};

/** Stops the page's clock, so that what waits goes on waiting for as long as somebody looks. */
const hold = async (page: Page) => {
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 1000);
};

test.describe("the frame", () => {
  test.beforeEach(({ page }) => visit(page, "home"));

  test("the first Tab offers to skip to the page", async ({ page }) => {
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "Skip to the page" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator("main")).toBeFocused();
  });

  test("the bar's places, and More as a menu", async ({ page }) => {
    for (const name of ["Home", "Apps", "People"]) {
      await tabTo(page, page.getByRole("link", { name, exact: true }));
    }
    const more = page.getByRole("button", { name: "More" });
    await tabTo(page, more);
    await page.keyboard.press("Enter");
    await expect(page.getByRole("menuitem", { name: "Groups" })).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(page.getByRole("menuitem", { name: "Agents and keys" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toBeHidden();
    await expect(more).toBeFocused();
  });

  test("the line: / to get there, arrows to move, Enter to choose", async ({ page }) => {
    const line = page.getByRole("combobox", { name: /Find something/ });
    await page.keyboard.press("/");
    await expect(line).toBeFocused();
    await expect(line).toHaveValue("");
    await expect(page.getByRole("option", { name: "Add an app" })).toBeVisible();
    await page.keyboard.type("give priya grafana");
    await expect(page.getByRole("option", { name: /Give Priya/ })).toBeVisible();

    // Enter alone does nothing: the person has to have pointed at something.
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("chosen")).toHaveText("");
    await expect(line).toHaveAttribute("aria-expanded", "false");

    // That closed the list. The arrow opens it, and points at the first at once or when pressed again.
    const pointed = page.locator("[role=option][data-focused]");
    await expect(async () => {
      if ((await pointed.count()) === 0) await line.press("ArrowDown");
      await expect(pointed).toHaveText(/Give Priya/, { timeout: 500 });
    }).toPass();
    await page.keyboard.press("ArrowDown");
    await expect(pointed).toHaveText(/^Priya Raman/);
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("chosen")).toHaveText("Priya Raman");
    await expect(line).toHaveValue("");
  });

  test("the line says what it cannot match, and Escape leaves it", async ({ page }) => {
    await page.keyboard.press("/");
    await page.keyboard.type("quarterly report");
    await expect(page.getByText("Nothing here is called that")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByText("Nothing here is called that")).toBeHidden();
  });

  test("Tab leaves the line, closing its results and giving the page back", async ({ page }) => {
    await page.keyboard.press("/");
    await expect(page.getByRole("listbox")).toBeVisible();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("listbox")).toBeHidden();
    await expect(page.locator("[aria-hidden=true] :focus")).toHaveCount(0);
    await expect(page.getByRole("link", { name: "Home", exact: true })).toBeVisible();
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  });

  test("Tab that only passes the line opens nothing; an arrow or a press does", async ({
    page,
  }) => {
    const line = page.getByRole("combobox", { name: /Find something/ });
    await tabTo(page, line);
    await expect(page.getByRole("listbox")).toBeHidden();
    await expect(line).toHaveAttribute("aria-expanded", "false");
    await page.keyboard.press("ArrowDown");
    await expect(page.getByRole("option", { name: "Add an app" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("listbox")).toBeHidden();
    await line.click();
    await expect(page.getByRole("option", { name: "Add an app" })).toBeVisible();
  });

  test("/ typed into a field stays in the field", async ({ page }) => {
    await visit(page, "parts");
    const field = page.getByRole("textbox", { name: "Name", exact: true });
    await field.focus();
    await page.keyboard.press("End");
    await page.keyboard.type("/x");
    await expect(field).toHaveValue("Grafana/x");
  });
});

test.describe("the parts", () => {
  test.beforeEach(({ page }) => visit(page, "parts"));

  test("a name is a handle that can be pressed", async ({ page }) => {
    await at(page, "names");
    await tabTo(page, page.locator("#names").getByRole("button", { name: /Tom Okafor/ }), 5);
  });

  test("a button waits where it is, then says what failed", async ({ page }) => {
    await at(page, "buttons");
    const add = page.locator("#buttons button", { hasText: /Riverside Lab|Adding…/ });
    await tabTo(page, add);
    await hold(page);
    await page.keyboard.press("Enter");
    await expect(add).toHaveText("Adding…");
    await expect(add).toHaveAttribute("aria-busy", "true");
    await expect(add).toBeFocused();
    await page.clock.resume();
    await expect(page.locator("#buttons").getByRole("alert")).toContainText(
      "Riverside Lab is already an outside login",
    );
    await expect(add).toHaveText("Add Riverside Lab");
    await expect(add).toBeFocused();
  });

  test("a request: yes, then undo, and the focus follows", async ({ page }) => {
    await at(page, "requests");
    const first = page.locator("#requests .ask").first();
    const yes = first.getByRole("button", { name: "Yes, make Tom an admin" });
    await tabTo(page, yes, 10);
    // The buttons of a list that has just come wait for a moment too.
    await expect(yes).toBeEnabled();
    await hold(page);
    await page.keyboard.press("Enter");
    const waiting = first.getByRole("button", { name: "Making Tom an admin…" });
    await expect(waiting).toBeFocused();
    await expect(waiting).toHaveAttribute("aria-busy", "true");
    await expect(first.getByRole("button", { name: "No" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await expect(first.getByRole("status")).toHaveText("Making Tom an admin…");
    await page.clock.resume();
    await expect(first.locator("[data-answered]")).toBeFocused();
    await expect(first).toContainText("You said yes. Tom Okafor is an admin.");
    await expect(first).toContainText("Mara Lindqvist");

    const undo = first.getByRole("button", { name: "Undo" });
    await tabTo(page, undo, 4);
    // The answer changed the height of the line, so its buttons wait for a moment.
    await expect(undo).toBeEnabled();
    await page.keyboard.press("Enter");
    await expect(yes).toBeFocused();
  });

  test("a request that fails stays waiting and says why", async ({ page }) => {
    const second = page.locator("#requests .ask").nth(1);
    const yes = second.getByRole("button", { name: "Yes, add it" });
    await expect(yes).toBeEnabled();
    await yes.focus();
    await page.keyboard.press("Enter");
    await expect(second.getByRole("alert")).toContainText("Load the page again");
    await expect(second.getByRole("button", { name: "Yes, add it" })).toBeVisible();
  });

  test("an entry of the log can be undone", async ({ page }) => {
    await at(page, "log");
    const undo = page.locator("#log .log-line").nth(1).getByRole("button", { name: "Undo" });
    await tabTo(page, undo, 30);
    await expect(undo).toHaveAccessibleDescription(/it-helper invited 2 people/);
    await page.keyboard.press("Enter");
    await expect(page.locator("#log").getByRole("alert").first()).toBeVisible();
  });

  test("every row of a list and a table can be reached and opened", async ({ page }) => {
    await at(page, "list");
    await tabTo(page, page.locator("#list button.row", { hasText: "Figma" }), 5);
    await page.keyboard.press("Tab");
    await expect(page.locator("#list button.row", { hasText: "Google Workspace" })).toBeFocused();
    await at(page, "table");
    await tabTo(page, page.locator("#table").getByRole("button", { name: /Ines Aldana/ }), 5);
    await page.keyboard.press("Tab");
    await expect(page.locator("#table").getByRole("button", { name: /Jonah Weiss/ })).toBeFocused();
  });

  test("a form: an error goes to its field and is tied to it", async ({ page }) => {
    const form = page.getByRole("form", { name: "Add Grafana" });
    const address = form.getByRole("textbox", { name: "Grafana's address" });
    await expect(form).not.toContainText("Not saved yet");
    await address.focus();
    await page.keyboard.press("Enter");
    await expect(address).toBeFocused();
    await expect(address).toHaveAttribute("aria-invalid", "true");
    await expect(address).toHaveAccessibleDescription(/This address is not https/);
    await expect(address).toHaveAccessibleDescription(/What people type/);

    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("https://grafana.example.com");
    await expect(form).toContainText("Not saved yet");
    await page.keyboard.press("Enter");
    await expect(form.getByRole("button", { name: "Adding Grafana…" })).toBeVisible();
    await expect(form.getByRole("button", { name: "Add Grafana for 18 people" })).toBeVisible();
    await expect(form.getByRole("alert")).toBeHidden();
    await expect(form).not.toContainText("Not saved yet");
  });

  test("a form: an error inside what is closed opens it, one with no field stands alone", async ({
    page,
  }) => {
    const form = page.getByRole("form", { name: "Add Grafana" });
    await form.getByRole("textbox", { name: "Grafana's address" }).fill("https://x.example.com");
    const summary = form.locator("summary", { hasText: "Advanced" });
    await summary.focus();
    await page.keyboard.press("Enter");
    const logout = form.getByRole("textbox", { name: /sign out/ });
    await tabTo(page, logout, 3);
    await page.keyboard.type("no");
    await summary.focus();
    await page.keyboard.press("Enter");
    await expect(logout).toBeHidden();

    await form.getByRole("textbox", { name: "Name", exact: true }).press("Enter");
    await expect(logout).toBeFocused();
    await expect(logout).toHaveAccessibleDescription(/That is not an address/);

    await logout.fill("");
    await form.getByRole("textbox", { name: "Name", exact: true }).fill("Taken");
    await page.keyboard.press("Enter");
    await expect(form.getByRole("alert")).toContainText("Give it another name.");
    await expect(form.getByRole("alert")).toContainText("name_taken");
  });

  test("a form's ticks are worked with Space", async ({ page }) => {
    const form = page.getByRole("form", { name: "Add Grafana" });
    const managers = form.getByRole("checkbox", { name: /Clinic managers/ });
    await managers.focus();
    await page.keyboard.press("Space");
    await expect(managers).not.toBeChecked();
    await page.keyboard.press("Tab");
    await expect(form.getByRole("checkbox", { name: /Practice IT/ })).toBeFocused();
  });

  test("Advanced opens and closes, and says what is in it", async ({ page }) => {
    const box = page.locator("#advanced details").nth(1);
    await expect(box.locator("summary")).toContainText("3 settings, 1 not the usual");
    await box.locator("summary").focus();
    await page.keyboard.press("Enter");
    await expect(box).toHaveAttribute("open", "");
    await expect(box.getByText("Not the usual", { exact: true })).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(box).not.toHaveAttribute("open", "");
  });

  test("a value is copied", async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await at(page, "values");
    const copy = page.locator("#values").getByRole("button", { name: "Copy auth_url" });
    await tabTo(page, copy, 10);
    await page.keyboard.press("Enter");
    await expect(copy).toHaveText("Copied");
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
      "https://login.example.com/authorize",
    );
  });

  test("a copy that the browser refuses says so", async ({ page }) => {
    await page.evaluate(() => {
      navigator.clipboard.writeText = () => Promise.reject(new Error("refused"));
    });
    const copy = page.locator("#values").getByRole("button", { name: "Copy client_id" });
    await copy.focus();
    await page.keyboard.press("Enter");
    await expect(page.locator("#values")).toContainText("Select it and copy it yourself");
  });

  test("Copy as opens, is walked, and gives the focus back", async ({ page }) => {
    const open = page.locator("#form").getByRole("button", { name: "Copy as…" });
    await open.focus();
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("dialog", { name: "Copy as" });
    await expect(dialog).toBeVisible();
    await tabTo(page, dialog.getByRole("button", { name: "Copy file" }), 5);
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(open).toBeFocused();
  });

  test("a secret is gone from the page once it is kept", async ({ page }) => {
    const secret = "example-secret-9fK2";
    await expect(page.locator("#secret")).toContainText(secret);
    await at(page, "secret");
    const saved = page.getByRole("button", { name: "I have saved it" });
    await tabTo(page, saved, 5);
    await expect(saved).toBeEnabled();
    await page.keyboard.press("Enter");
    await expect(page.locator(".secret-kept")).toBeFocused();
    await expect(page.getByRole("log")).toContainText("will not be shown again");
    expect(await page.content()).not.toContain(secret);
  });

  test("a plan that takes something away waits for the tick", async ({ page }) => {
    await at(page, "plan");
    const plan = page.locator("#plan .plan");
    const apply = plan.getByRole("button", { name: /Apply all|Applying/ });
    await tabTo(page, apply, 5);
    await expect(apply).toHaveAttribute("aria-disabled", "true");
    await expect(apply).toHaveAccessibleDescription(/Tick the line above first/);
    await page.keyboard.press("Enter");
    await expect(apply).toHaveText("Apply all 3 changes");

    const tick = plan.getByRole("checkbox", { name: "I have seen that 14 people lose Nextcloud." });
    await tick.focus();
    await page.keyboard.press("Space");
    await page.keyboard.press("Tab");
    await expect(apply).not.toHaveAttribute("aria-disabled", "true");
    await page.keyboard.press("Enter");
    await expect(apply).toHaveText("Applying…");
    await expect(apply).toHaveText("Apply all 3 changes");

    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    await expect(plan.getByRole("alert")).toBeVisible();
  });

  test("a test sign-in shows where it stopped, and the rest on asking", async ({ page }) => {
    const steps = page.locator("#steps ol").first();
    await expect(steps.getByText("redirect_uri_not_allowed", { exact: true })).toBeVisible();
    await expect(steps.getByText("302 to the sign-in page")).toBeHidden();
    await steps.locator("summary").first().focus();
    await page.keyboard.press("Enter");
    await expect(steps.getByText("302 to the sign-in page")).toBeVisible();
  });

  test("confirmation: the way out has the focus and Escape takes it", async ({ page }) => {
    const trigger = page.getByRole("button", { name: "Remove Notion" });
    await at(page, "confirm");
    await tabTo(page, trigger, 3);
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("alertdialog", { name: "Remove Notion?" });
    await expect(dialog).toContainText("30 people can no longer sign in to it.");
    await expect(dialog.getByRole("button", { name: "Keep Notion" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(trigger).toBeFocused();

    await page.keyboard.press("Enter");
    const yes = dialog.getByRole("button", { name: "Yes, remove Notion" });
    await tabTo(page, yes, 3);
    await expect(yes).toBeEnabled();
    await page.keyboard.press("Enter");
    // While it runs it cannot be dismissed.
    await page.keyboard.press("Escape");
    await expect(dialog).toBeVisible();
    await expect(dialog).toBeHidden();
  });

  test("confirmation: what fails is said inside, and the dialog stays", async ({ page }) => {
    await page.getByRole("button", { name: "End Tom's membership" }).last().focus();
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("alertdialog");
    const yes = dialog.getByRole("button", { name: "Yes, end it" });
    await yes.focus();
    await expect(yes).toBeEnabled();
    await page.keyboard.press("Enter");
    await expect(dialog.getByRole("alert")).toBeVisible();
    await expect(dialog).toBeVisible();
  });

  test("a time gives its exact self on focus, and Escape puts it away", async ({ page }) => {
    await at(page, "times");
    const time = page.locator("#times time").first();
    const exact = page.locator("#times [role=tooltip]").first();
    await expect(exact).toBeHidden();
    await tabTo(page, time, 3);
    await expect(exact).toBeVisible();
    await expect(exact).toContainText("23 December 2026");
    await expect(time).toHaveAccessibleDescription(/CET/);
    await page.keyboard.press("Escape");
    await expect(exact).toBeHidden();
  });

  test("a time gives its exact self on hover too", async ({ page }) => {
    await page.locator("#times time").first().hover();
    await expect(page.locator("#times [role=tooltip]").first()).toBeVisible();
  });

  test("a failure offers to try again", async ({ page }) => {
    await at(page, "errors");
    await tabTo(page, page.locator("#errors").getByRole("button", { name: "Try again" }), 3);
  });

  test("an organization's colour is used, and refused when it cannot be read", async ({ page }) => {
    const form = page.getByRole("form", { name: "Your colour" });
    const field = form.getByRole("textbox");
    const swatch = page.getByTestId("swatch");
    await expect(swatch).toHaveCSS("background-color", "rgb(47, 111, 219)");
    await field.fill("#ffd400");
    await expect(swatch).toHaveCSS("background-color", "rgb(255, 212, 0)");
    await field.fill("#ffd40080");
    await expect(swatch).toBeHidden();
    await expect(field).toHaveAccessibleDescription(/see-through/);
  });
});

for (const [view, title, action] of [
  ["not-found", "There is nothing here", "Go to Home"],
  ["not-allowed", "You cannot open this", "Go to my apps"],
  ["offline", "You are offline", "Try again"],
] as const) {
  test(`${view}: says so, and the way on can be reached`, async ({ page }) => {
    await visit(page, view);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(title);
    await tabTo(page, page.locator("main").getByText(action), 20);
  });
}
