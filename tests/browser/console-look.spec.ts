import { ask, beside, northwind, pictures } from "./console.ts";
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
  const view = panel.getByRole("img", { name: "The sign-in page as it looks, on a phone" });
  const drawn = panel.frameLocator("iframe");
  await expect(drawn.getByText("Use your passkey")).toBeVisible();
  await expect(drawn.locator("script")).toHaveCount(0);
  await expect(drawn.getByText("Passkeys need JavaScript.")).toHaveCount(0);
  await expect(view).toBeVisible();
  // No script runs in it and no form is sent, and nothing in it is the console's.
  const frame = panel.locator("iframe");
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
  expect(await panel.locator("iframe").getAttribute("srcdoc")).not.toMatch(/<script|javascript:|<[^>]*\son[a-z]+=/i);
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
