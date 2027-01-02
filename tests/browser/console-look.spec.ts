import type { Browser, Page } from "@playwright/test";
import { ask, beside, held, northwind, pictures } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

// 90 by 240.
const TALL =
  "iVBORw0KGgoAAAANSUhEUgAAAFoAAADwCAMAAAC38YO4AAAAA1BMVEUaf2RUs9sEAAAALElEQVR42u3BAQ0AAADCoPdPbQ43oAAAAAAAAAAAAAAAAAAAAAAAAAAAAD4MVVAAATLyqiYAAAAASUVORK5CYII=";

const file = (bytes: Buffer) => ({ name: "logo.png", mimeType: "image/png", buffer: bytes });

interface Look {
  set: Record<string, string | null> & { picture: object | null };
}

test("an admin sets the look of the organization and of one app", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  const { home, apps } = await northwind(hallkeep, page);
  const read = () => ask<Look>(page, hallkeep, "GET" as "POST", "/look");
  await page.goto(`${home}/settings`);
  const row = page.getByRole("button", { name: /Look of the sign-in pages/ });
  await expect(row).toContainText("As Hallkeep draws it");
  await row.click();
  const panel = beside(page);
  // The sign-in page itself, as the server draws it, which nobody can get into.
  const view = panel.getByRole("img", { name: /^The sign-in page as it looks, on a phone/ });
  const drawn = panel.frameLocator(".look-preview iframe");
  await expect(drawn.getByText("Use your passkey")).toBeVisible();
  await expect(drawn.locator("script")).toHaveCount(0);
  await expect(drawn.getByText("Passkeys need JavaScript.")).toHaveCount(0);
  await expect(view).toBeVisible();
  // No script runs in it and no form is sent, and nothing in it is the console's.
  const frame = panel.locator(".look-preview iframe");
  await expect(frame).toHaveAttribute("sandbox", "allow-same-origin");
  await expect(frame).toHaveAttribute("inert", "");
  // Nothing in it would run either: no script, no handler and no address that is one.
  expect(await frame.getAttribute("srcdoc")).not.toMatch(/<script|javascript:|<[^>]*\son[a-z]+=/i);
  await expect(frame).toHaveAttribute("title", "The sign-in page as it looks, on a phone");
  await expect(view).toHaveAccessibleDescription(
    "What apps without a look of their own show: the sign-in page as Hallkeep draws it. " +
      "A colour shows here before you save it, a picture as soon as you choose it, " +
      "and everything else once it is saved. It shows the passkey alone: the other ways to sign in that your organization takes stand on the page too. Nothing in it can be pressed.",
  );

  // A file that the server would not even read is told of here.
  const choose = panel.locator('input[data-picture="picture"]');
  await choose.setInputFiles(file(Buffer.alloc(512 * 1024 + 1)));
  await expect(panel).toContainText("This picture is larger than 512 KB. Nothing was changed.");
  // Another kind is told of by the server.
  await choose.setInputFiles(file(Buffer.from("<svg/>")));
  await expect(panel).toContainText("picture_refused");
  await expect(panel.getByRole("img", { name: "As it is now" })).toHaveCount(0);
  await choose.setInputFiles(file(Buffer.from(TALL, "base64")));
  await expect(panel.getByRole("img", { name: "As it is now" })).toBeVisible();
  await expect(panel).not.toContainText("picture_refused");
  // It is live, and that is said, also where a colour beside it is not saved.
  await expect(
    panel.getByRole("status").filter({ hasText: "On the sign-in pages now." }),
  ).toBeVisible();
  await expect(row).toContainText("With a picture");

  await panel.getByLabel("Colour", { exact: true }).fill("not a colour");
  await panel.getByRole("button", { name: "Save" }).click();
  await expect(panel.getByLabel("Colour", { exact: true })).toHaveAttribute("aria-invalid", "true");
  await panel.getByLabel("Colour", { exact: true }).fill("#1a7f64");
  // The colour is in the view before it is saved, and nothing else is changed by that.
  await expect(drawn.locator('link[href$="/look/1a7f64.css"]')).toHaveCount(1);
  expect((await read()).set.colour).toBeNull();
  await expect(panel.getByLabel("Or pick a colour")).toHaveValue("#1a7f64");
  await panel.getByText("Advanced").click();
  await panel.getByLabel("Line of text").fill("Lost? Ask the front desk.");
  await panel.getByLabel("Address for help").fill("https://example.com/help");
  await panel.getByRole("button", { name: "Save" }).click();
  await expect(panel).toContainText("Saved");
  await expect(row).toContainText("With a picture, a colour, a line of text and links");
  await expect.poll(async () => (await read()).set.line).toBe("Lost? Ask the front desk.");
  await expect(drawn.getByText("Lost? Ask the front desk.")).toBeVisible();
  // Tab goes through the form and past the view, never into it.
  await panel.getByLabel("Line of text").focus();
  for (let pressed = 0; pressed < 12; pressed += 1) {
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement?.tagName)).not.toBe("IFRAME");
  }

  // What is left empty is set no more.
  await panel.getByLabel("Line of text").fill("");
  await panel.getByRole("button", { name: "Save" }).click();
  await expect(row).toContainText("With a picture, a colour and links");
  await panel.getByRole("button", { name: "Take the picture away" }).click();
  await page.getByRole("button", { name: "Keep the picture" }).click();
  expect((await read()).set.picture).not.toBeNull();
  await panel.getByRole("button", { name: "Take the picture away" }).click();
  await page.getByRole("button", { name: "Yes, take it away" }).click();
  await expect(panel.getByRole("button", { name: "Choose a picture", exact: true })).toBeFocused();
  await expect(panel).toContainText("No picture.");
  await expect(row).toContainText("With a colour and links");

  // An app takes the organization's where it has nothing, and says so.
  await page.goto(`${home}/apps?open=app.${apps.get("wiki")}`);
  await expect(panel).toContainText("As the organization's");
  await panel.getByRole("button", { name: "Change how its sign-in looks" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Wiki");
  await expect(panel).toContainText("Left empty, the organization's is used: #1a7f64");
  // The app's view has no script, no handler and no address that is one either.
  await expect(drawn.getByText("Use your passkey")).toBeVisible();
  expect(await panel.locator(".look-preview iframe").getAttribute("srcdoc")).not.toMatch(/<script|javascript:|<[^>]*\son[a-z]+=/i);
  await panel.getByLabel("Colour", { exact: true }).fill("#7a1f5c");
  await panel.getByRole("button", { name: "Save" }).click();
  await expect
    .poll(async () => {
      const path = `/apps/${apps.get("wiki")}/look`;
      return (await ask<Look>(page, hallkeep, "GET" as "POST", path)).set.colour;
    })
    .toBe("#7a1f5c");
  expect((await read()).set.colour).toBe("#1a7f64");
  await panel.getByRole("button", { name: "Back to Wiki" }).click();
  await expect(panel).toContainText("With a colour");
});

/** A word in one ink, as a logo that is made for one shade of screen. */
async function word(browser: Browser, ink: string): Promise<Buffer> {
  const page = await browser.newPage({ viewport: { width: 240, height: 72 } });
  await page.setContent(`<body style="margin:0;color:${ink};font:700 34px/72px system-ui">Northwind</body>`);
  const picture = await page.screenshot({ omitBackground: true });
  await page.close();
  return picture;
}

/** The picture that the full view shows, by the address that the browser took for it, or none. */
const pictured = (page: Page) =>
  beside(page)
    .locator(".look-preview iframe")
    .evaluate((frame: HTMLIFrameElement) => {
      const img = frame.contentDocument?.querySelector<HTMLImageElement>("img.look-picture");
      return img?.checkVisibility() ? new URL(img.currentSrc).pathname : "none";
    });

/** How light the ground of the page in the full view is, from 0 to 1. */
const ground = (page: Page) =>
  beside(page)
    .frameLocator(".look-preview iframe")
    .locator("body")
    .evaluate((body) => Number(/oklch\(([\d.]+)/.exec(getComputedStyle(body).backgroundColor)?.[1]));

test("the view is seen as on a light screen and as on a dark one, which changes nothing else", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  test.setTimeout(90_000);
  const { home } = await northwind(hallkeep, page);
  const put = async (part: string, ink: string) => {
    const answer = await page.request.put(
      `${hallkeep.address}/api/v1/organizations/northwind-dental/look/${part}`,
      {
        headers: { "content-type": "image/png", origin: hallkeep.address },
        data: await word(browser, ink),
      },
    );
    expect(answer.ok(), await answer.text()).toBe(true);
    return ((await answer.json()) as { set: Record<string, { address: string } | null> }).set;
  };
  const dark = (await put("picture-dark", "#e8f4ef")).picture_dark?.address ?? "";
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto(`${home}/settings?open=setting.look`);
  const panel = beside(page);
  const shade = (name: string) => panel.getByRole("radio", { name });
  await expect(panel.getByRole("group", { name: "Show the view in" })).toBeVisible();
  // It starts as this screen is. A picture for dark screens alone is on no light one.
  await expect(shade("Light")).toBeChecked();
  await expect(panel.getByRole("img", { name: /with a light screen$/ })).toBeVisible();
  await expect.poll(() => ground(page)).toBeGreaterThan(0.8);
  await expect.poll(() => pictured(page)).toBe("none");
  await shade("Dark").check();
  await expect(panel.getByRole("img", { name: /with a dark screen$/ })).toBeVisible();
  await expect.poll(() => ground(page)).toBeLessThan(0.3);
  await expect.poll(() => pictured(page)).toBe(dark);

  const light = (await put("picture", "#10231d")).picture?.address ?? "";
  // The console's own screen is dark, and nothing is chosen yet: the view is dark.
  await page.emulateMedia({ colorScheme: "dark" });
  await page.reload();
  await expect(shade("Dark")).toBeChecked();
  await expect.poll(() => pictured(page)).toBe(dark);
  await shade("Light").check();
  await expect.poll(() => ground(page)).toBeGreaterThan(0.8);
  await expect.poll(() => pictured(page)).toBe(light);
  // Nothing of it is a change of the form, and nothing is kept of it.
  await expect(panel).not.toContainText("Not saved");
  await held(page, "look-shade", "dark-console-light-view");
  await page.reload();
  await expect(shade("Dark")).toBeChecked();
});

test("on a phone the colour is seen to change beside its field, also over a keyboard", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.setViewportSize({ width: 360, height: 740 });
  await page.goto(`${home}/settings?open=setting.look`);
  const panel = beside(page);
  const field = panel.getByLabel("Colour", { exact: true });
  const small = panel.locator(".look-small");
  await expect(panel.frameLocator(".look-small iframe").getByText("Use your passkey")).toBeAttached();
  // For the eye alone: the full view under the form is the one that is read out.
  await expect(small).toHaveAttribute("aria-hidden", "true");
  await expect(panel.getByRole("img", { name: /^The sign-in page/ })).toHaveCount(1);
  // What is left of the screen over a keyboard.
  await page.setViewportSize({ width: 360, height: 400 });
  await field.fill("#7a1f5c");
  await field.evaluate((input) => input.scrollIntoView({ block: "center" }));
  await expect(panel.frameLocator(".look-small iframe").locator('link[href$="/look/7a1f5c.css"]')).toHaveCount(1);
  // The part of the page that has the colour stands level with the field, all of which is on the screen.
  const filled = await panel.locator(".look-small iframe").evaluate((frame: HTMLIFrameElement) => {
    const answer = frame.contentDocument?.querySelector(".answer")?.getBoundingClientRect();
    const window = frame.parentElement?.getBoundingClientRect();
    const at = frame.getBoundingClientRect();
    const scale = at.width / frame.offsetWidth;
    return {
      top: Math.max(at.top + (answer?.top ?? 0) * scale, window?.top ?? 0),
      bottom: Math.min(at.top + (answer?.bottom ?? 0) * scale, window?.bottom ?? 0),
    };
  });
  const of = await field.boundingBox();
  const over = Math.min(filled.bottom, (of?.y ?? 0) + (of?.height ?? 0)) - Math.max(filled.top, of?.y ?? 0);
  expect(over, JSON.stringify({ filled, of })).toBeGreaterThan(30);
  expect(filled.top).toBeGreaterThan(0);
  expect(filled.bottom).toBeLessThan(400);
  // And it lies over no field and no button of the form, closed or open.
  await panel.getByText("Advanced").click();
  const covered = await panel.locator(".look-form").evaluate((form) => {
    const view = form.querySelector(".look-small")?.getBoundingClientRect();
    if (view === undefined) return ["no view"];
    return [...form.querySelectorAll("input, textarea, button, summary")]
      .filter((one) => {
        const at = one.getBoundingClientRect();
        return at.left < view.right && at.right > view.left && at.top < view.bottom && at.bottom > view.top;
      })
      .map((one) => one.outerHTML.slice(0, 80));
  });
  expect(covered).toEqual([]);
  await held(page, "look-phone-typing", "360-light");
  // With room beside the form, the full view is there and the small one is not.
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(small).toBeHidden();
});

pictures(async ({ look, apps, page, hallkeep }) => {
  const send = await page.request.put(
    `${hallkeep.address}/api/v1/organizations/northwind-dental/look/picture`,
    {
      headers: { "content-type": "image/png", origin: hallkeep.address },
      data: Buffer.from(TALL, "base64"),
    },
  );
  expect(send.ok(), await send.text()).toBe(true);
  const open = async () => {
    await page.getByText("Advanced").last().click();
  };
  await look("look", "/settings?open=setting.look", open);
  await look("look-of-app", `/apps?open=app-look.${apps.get("wiki")}`);
  await look("look-on-app", `/apps?open=app.${apps.get("wiki")}`, () =>
    page.getByRole("button", { name: "Change how its sign-in looks" }).scrollIntoViewIfNeeded(),
  );
});
