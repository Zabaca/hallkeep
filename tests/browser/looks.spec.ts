// Ticket 43: six looks, one of them ugly on purpose, over the pages that take one, light and dark, on a phone
// and on a desk. With PICTURES set to a folder it leaves a picture of each there, for someone to look at:
//
//   PICTURES=/tmp/looks scripts/test-browser looks.spec.ts

import AxeBuilder from "@axe-core/playwright";
import type { Browser, Page } from "@playwright/test";
import { App, anotherOrganization } from "./app.ts";
import { ask } from "./console.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, listen, setUp, test } from "./hallkeep.ts";
import { digitsOf } from "./post.ts";

interface Look {
  colour: string;
  line?: string;
  links?: boolean;
  /** Width, height and what stands in it, for a light screen and for a dark one. */
  picture?: Drawn;
  dark?: Drawn;
}

type Drawn = readonly [number, number, string];

const mark = (ground: string, ink: string) =>
  `<div style="display:flex;align-items:center;height:100%;background:${ground};color:${ink};font:700 34px system-ui;padding-left:12px">Northwind</div>`;

/** A picture that looks like a form to type into. */
const FORM = `<div style="height:100%;box-sizing:border-box;padding:120px;background:#fff;color:#000;font:600 56px system-ui">
  <p>Sign in again</p>
  <p>Password</p><div style="border:6px solid #000;height:110px"></div>
  <div style="margin-top:80px;background:#0a58ca;color:#fff;text-align:center;padding:36px">Continue</div></div>`;

const LINE = "Welcome back. Lost? Ask the front desk.";

const LOOKS: Record<string, Look> = {
  usual: {
    colour: "#1a7f64",
    line: LINE,
    links: true,
    picture: [240, 72, mark("transparent", "#10231d")],
    dark: [240, 72, mark("transparent", "#e8f4ef")],
  },
  white: { colour: "#ffffff", line: LINE },
  black: { colour: "#000000", links: true },
  neon: { colour: "#39ff14", picture: [90, 240, mark("#111", "#39ff14")] },
  wide: { colour: "#7a1f5c", picture: [1024, 64, mark("#7a1f5c", "#fff")] },
  ugly: {
    colour: "#ffff00",
    line: "TYPE YOUR PASSWORD AGAIN IN THE BOX ABOVE OR YOU WILL BE LOCKED OUT OF EVERYTHING BY FRIDAY NOON. DO IT NOW. YES NOW.",
    links: true,
    picture: [1024, 1024, FORM],
  },
};

const PASSWORD = "seven green boats";

const ADDRESSES = {
  help_address: "https://example.com/help",
  terms_address: "https://example.com/terms",
  privacy_address: "https://example.com/privacy",
};

async function draw(browser: Browser, [width, height, html]: Drawn): Promise<Buffer> {
  const page = await browser.newPage({ viewport: { width, height } });
  await page.setContent(`<body style="margin:0;height:100vh">${html}</body>`);
  const picture = await page.screenshot({ omitBackground: true });
  await page.close();
  return picture;
}

/** As an admin sets it, who signed in a moment ago. */
async function dress(hallkeep: Hallkeep, page: Page, browser: Browser, look: Look) {
  const { colour, line, links } = look;
  await ask(page, hallkeep, "PATCH", "/look", { colour, line, ...(links ? ADDRESSES : {}) });
  const parts = [
    ["picture", look.picture],
    ["picture-dark", look.dark],
  ] as const;
  for (const [part, picture] of parts) {
    if (!picture) continue;
    const to = `${hallkeep.address}/api/v1/organizations/northwind-dental/look/${part}`;
    const answer = await page.request.put(to, {
      headers: { "content-type": "image/png", origin: hallkeep.address },
      data: await draw(browser, picture),
    });
    expect(answer.ok(), await answer.text()).toBe(true);
  }
}

/** A password and a second step for the owner, who is signed in on `page`. */
async function secondStep(hallkeep: Hallkeep, page: Page) {
  await page.goto(`${hallkeep.address}/ways-in`);
  await page.getByRole("button", { name: "Send a code to it" }).click();
  await page.getByLabel(/^The six digits/).fill(await hallkeep.mailbox.digits("robin@example.com"));
  await page.getByRole("button", { name: "This address is mine" }).click();
  await page.goto(`${hallkeep.address}/ways-in/password`);
  await page.getByLabel("Your new password").fill(PASSWORD);
  await page.getByRole("button", { name: "Set it" }).click();
  await page.goto(`${hallkeep.address}/ways-in/second-step`);
  await page.getByText("I cannot use the picture").click();
  const key = await page.locator("code.secret").innerText();
  await page.getByLabel(/^The six digits/).fill(digitsOf(key));
  await page.getByRole("button", { name: "Turn it on" }).click();
  await page.locator(".codes").waitFor();
}

/** A page at a device of its own, which hears what every page hears. */
async function somebody(browser: Browser, complaints: string[]): Promise<Page> {
  const context = await browser.newContext();
  const page = await context.newPage();
  listen(page, complaints);
  await Device.in(context, page);
  return page;
}

/**
 * Looks at the page that is open in the four ways, and holds it to the rules. `takes` is whether it is one that
 * takes the look, and `colour` whether it takes no more of it than that.
 */
async function held(page: Page, name: string, look: Look, takes: "all" | "colour" | "none") {
  for (const width of [360, 1280]) {
    await page.setViewportSize({ width, height: width === 360 ? 740 : 800 });
    for (const colorScheme of ["light", "dark"] as const) {
      const where = `${name} at ${width} in ${colorScheme}`;
      await page.emulateMedia({ colorScheme });
      const accent = await page.evaluate(() =>
        getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
      );
      expect(accent === look.colour, `${where}: the colour`).toBe(takes !== "none");
      const lines = takes === "all" && look.line ? 1 : 0;
      await expect(page.locator(".quoted blockquote"), where).toHaveCount(lines);
      const pictures = takes === "all" && look.picture ? 1 : 0;
      await expect(page.locator("img.look-picture"), where).toHaveCount(pictures);
      // Nothing of a look but the colour is where somebody types or presses.
      const there =
        ".answer :is(img, picture, figure, blockquote, a[href^='https://example.com/'])";
      await expect(page.locator(there), where).toHaveCount(0);
      const over = await page.evaluate(
        () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
      );
      expect(over, `${where}: sideways`).toBe(0);
      const { violations } = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
      expect(violations, where).toEqual([]);
      const folder = process.env.PICTURES;
      if (folder) {
        await page.screenshot({
          path: `${folder}/${name}-${width}-${colorScheme}.png`,
          fullPage: true,
        });
      }
    }
  }
}

for (const [name, look] of Object.entries(LOOKS)) {
  test(`the ${name} look reads on every page that takes it`, async ({
    hallkeep,
    device: _,
    page,
    browser,
    complaints,
  }) => {
    test.setTimeout(240_000);
    await setUp(hallkeep, page);
    hallkeep.manage();
    const app = await App.add(hallkeep, "wiki");
    try {
      await dress(hallkeep, page, browser, look);
      const rules = { methods: ["passkey", "password", "email_code"], second_step: false };
      await hallkeep.database`UPDATE organizations SET rules = ${hallkeep.database.json(rules)}
        WHERE name = 'northwind-dental'`;
      await secondStep(hallkeep, page);
      hallkeep.run("person", "invite", "sam@example.com");
      const invitation = await hallkeep.mailbox.invitation("sam@example.com");
      const at = (path: string) => `${hallkeep.address}${path}`;
      const see = (on: Page, of: string, takes: "all" | "colour" | "none" = "all") =>
        held(on, `${name}-${of}`, look, takes);

      const stranger = await somebody(browser, complaints);
      await stranger.goto(invitation);
      await see(stranger, "invitation");
      await stranger.goto(`${invitation}/password`);
      await see(stranger, "invitation-password");
      await stranger.goto(app.address);
      const request = new URL(stranger.url()).search;
      // The one that is held to the first screen of a phone, with all that the look puts above it.
      await stranger.setViewportSize({ width: 360, height: 740 });
      const button = await stranger.getByRole("button", { name: "Use your passkey" }).boundingBox();
      const bottom = (button?.y ?? 740) + (button?.height ?? 740);
      console.log(`${name}: the passkey button is from ${button?.y} to ${bottom} of 740`);
      expect(bottom, "the passkey button on a phone's first screen").toBeLessThanOrEqual(740);
      await see(stranger, "sign-in");
      await stranger.getByText("Another way", { exact: true }).click();
      await see(stranger, "another-way");
      await stranger.goto(at(`/sign-in/password${request}`));
      await see(stranger, "password");
      await stranger.getByLabel("Your email address").fill("robin@example.com");
      await stranger.getByLabel("Your password").fill(PASSWORD);
      await stranger.getByRole("button", { name: "Sign in" }).click();
      await expect(stranger.getByLabel(/^The six digits/)).toBeVisible();
      await see(stranger, "second-step");
      await stranger.goto(at(`/sign-in/code${request}`));
      await see(stranger, "code");
      await stranger.getByLabel("Your email address").fill("lee@example.com");
      await stranger.keyboard.press("Enter");
      await expect(stranger.getByLabel("The six digits")).toBeVisible();
      await see(stranger, "digits");
      await stranger.goto(at("/sign-in"));
      await see(stranger, "sign-in-no-app");
      await stranger.goto(at("/recover"));
      await see(stranger, "recover", "none");
      await stranger.goto(at("/none"));
      await see(stranger, "no-page", "none");
      await stranger.context().close();

      await page.goto(at("/apps"));
      await see(page, "apps", "colour");
      await page.goto(at("/ways-in"));
      await see(page, "ways-in", "none");
      await page.goto(app.address);
      await see(page, "no-access");
      hallkeep.run("access", "grant", "--app", "wiki", "--person", "robin@example.com");
      await anotherOrganization(hallkeep);
      await page.goto(app.address);
      await see(page, "choose");
      await page.getByRole("link", { name: "Open it in Northwind Dental" }).click();
      await expect(page.getByText("Hello Robin Vega")).toBeVisible();
      await page.goto(await app.signOut(false));
      await see(page, "sign-out");
      // Joining is asked of somebody who is signed in and is not there yet.
      await hallkeep.database.unsafe(`SET session_replication_role = replica;
        DELETE FROM memberships WHERE organization_id =
          (SELECT id FROM organizations WHERE name = 'northwind-dental');
        SET session_replication_role = origin`);
      await page.goto(invitation);
      await expect(page.getByRole("heading", { level: 1 })).toContainText("Join Northwind Dental");
      await see(page, "join");
    } finally {
      app.stop();
    }
  });
}
