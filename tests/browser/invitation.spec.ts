import AxeBuilder from "@axe-core/playwright";
import type { Browser, Page } from "@playwright/test";
import { App } from "./app.ts";
import { Device, linkIn } from "./device.ts";
import { expect, Hallkeep, setUp, test as base } from "./hallkeep.ts";
import { Post } from "./post.ts";

const test = base.extend<{ post: Post }>({
  // biome-ignore lint/correctness/noEmptyPattern: Playwright reads what is asked for from here.
  post: async ({}, use) => {
    const post = await Post.open();
    await use(post);
    post.close();
  },
  hallkeep: async ({ post }, use) => {
    const hallkeep = await Hallkeep.start(post.settings);
    await use(hallkeep);
    await hallkeep.stop();
  },
});

/** Another person at a device of their own. */
async function somebody(browser: Browser): Promise<Page> {
  const context = await browser.newContext();
  const page = await context.newPage();
  await Device.in(context, page);
  return page;
}

/** An app that everybody in the group Staff may open. */
async function anApp(hallkeep: Hallkeep): Promise<App> {
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  hallkeep.run("group", "add", "staff");
  hallkeep.run("access", "grant", "--app", "wiki", "--group", "staff");
  return app;
}

test("a letter brings somebody in and to an app within two minutes", async ({
  hallkeep,
  post,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  const app = await anApp(hallkeep);

  const began = Date.now();
  hallkeep.run("person", "invite", "sam@example.com", "--group", "staff");
  const link = await post.linkTo("sam@example.com");
  const sams = await somebody(browser);
  await sams.goto(link);
  await expect(sams.getByRole("heading", { level: 1 })).toHaveText("Join Northwind Dental");
  await expect(sams.getByText("sam@example.com")).toBeVisible();
  // With the keyboard alone.
  await sams.getByLabel("Your name").focus();
  await sams.keyboard.type("Sam Ito");
  await sams.keyboard.press("Enter");
  await expect(sams).toHaveURL(`${hallkeep.address}/apps`);
  await sams.goto(app.address);
  await expect(sams.locator("body")).toContainText("Hello Sam Ito");
  const took = Date.now() - began;
  console.log(`from the command to signed in to the app: ${took} ms`);
  expect(took).toBeLessThan(120_000);

  await sams.goto(link);
  await expect(sams.getByRole("heading", { level: 1 })).toHaveText(
    "This invitation does not work any more",
  );
  app.stop();
});

test("someone of another organization joins as who they are, and opens an app", async ({
  hallkeep,
  post,
  device: _,
  page,
  browser,
}) => {
  await setUp(hallkeep, page);
  const app = await anApp(hallkeep);
  const made = hallkeep.run("organization", "create", "Southwind", "--owner", "kim@example.com");
  const kims = await somebody(browser);
  await kims.goto(linkIn(made));
  await kims.getByLabel("Your name").fill("Kim Lund");
  await kims.getByRole("button", { name: "Make your passkey" }).click();
  await expect(kims).toHaveURL(`${hallkeep.address}/console/southwind`);

  // Signed out, and the page says nothing of whether they are known.
  await kims.goto(`${hallkeep.address}/apps`);
  await kims.getByRole("button", { name: "Sign out" }).click();
  hallkeep.run("person", "invite", "kim@example.com", "--group", "staff");
  await kims.goto(await post.linkTo("kim@example.com"));
  await kims.getByText("I sign in here already").click();
  await kims.getByRole("button", { name: "Sign in to join" }).click();
  await kims.getByRole("button", { name: "Use your passkey" }).click();
  await expect(kims.getByRole("heading", { level: 1 })).toHaveText(
    "Join Northwind Dental as Kim Lund?",
  );
  await kims.getByRole("button", { name: "Join as Kim Lund" }).click();
  await expect(kims).toHaveURL(new RegExp(`^${hallkeep.address}/console`));
  await kims.goto(app.address);
  await expect(kims.locator("body")).toContainText("Hello Kim Lund");
  const [people] = await hallkeep.database`SELECT count(*)::int AS count FROM people`;
  expect(people?.count).toBe(2);
  app.stop();
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`an invitation at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
      browser,
    }) => {
      const fits = async (page: Page, where: string) => {
        await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
        await page.setViewportSize({ width, height: 800 });
        const { violations } = await new AxeBuilder({ page }).analyze();
        expect(violations, where).toEqual([]);
        const over = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect(over, where).toBe(0);
      };
      await setUp(hallkeep, page);
      const long = `${"a-very-long-name".repeat(3)}@${"department.".repeat(5)}example.com`;
      const made = hallkeep.run("organization", "create", "Southwind", "--owner", long);
      const link = linkIn(made);
      await page.goto(link);
      await page.getByText("I am not Robin Vega").click();
      await fits(page, "for someone who is signed in");
      const other = await somebody(browser);
      await other.goto(link);
      await other.getByText("I sign in here already").click();
      await fits(other, "for somebody new");
      await other.goto(`${hallkeep.address}/invitation/none`);
      await fits(other, "over");

      // For somebody who was there before.
      hallkeep.manage("northwind-dental");
      // An agent gets the link only when a person allows it, which is not what this is about.
      await hallkeep.database.unsafe(
        "UPDATE hallkeep.organizations SET agents_need_approval = false",
      );
      const invite = () =>
        linkIn(hallkeep.run("person", "invite", "sam@example.com", "--hand-me-the-link"));
      const sams = await somebody(browser);
      await sams.goto(invite());
      await sams.getByLabel("Your name").fill("Sam Ito");
      await sams.getByRole("button", { name: "Make your passkey" }).click();
      await expect(sams).toHaveURL(`${hallkeep.address}/apps`);
      hallkeep.run("person", "end", "sam@example.com");
      await other.goto(invite());
      await expect(other.getByRole("button", { name: "Sign in to join" })).toBeVisible();
      await expect(other.getByLabel("Your name")).toBeHidden();
      await fits(other, "for somebody who comes back");
      await other.getByText("I cannot sign in that way any more").click();
      await expect(other.getByLabel("Your name")).toBeVisible();
      await fits(other, "for somebody who comes back without their passkey");
    });
  }
}
