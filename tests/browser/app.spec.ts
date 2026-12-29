// Signing in to an app, as a person in a browser goes through it.

import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { anotherOrganization, App } from "./app.ts";
import { Device } from "./device.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";
import { ask } from "./console.ts";
import { byKeyboard } from "./keyboard.ts";

const access = ["--app", "wiki", "--person", "robin@example.com"];

/** For someone to look at, with PICTURES set to a folder. */
async function shot(page: Page, name: string) {
  const folder = process.env.PICTURES;
  if (folder) await page.screenshot({ path: `${folder}/${name}.png`, fullPage: true });
}

async function withApp(hallkeep: Hallkeep, page: Page, check: (app: App) => Promise<void>) {
  await setUp(hallkeep, page);
  hallkeep.manage();
  const app = await App.add(hallkeep, "wiki");
  try {
    await check(app);
  } finally {
    app.stop();
  }
}

test("an app signs someone in, and later without a word", async ({ hallkeep, device: _, page }) => {
  await withApp(hallkeep, page, async (app) => {
    hallkeep.run("access", "grant", ...access);
    await page.getByRole("button", { name: "Sign out" }).click();
    await page.goto(app.address);
    await expect(page).toHaveURL(new RegExp(`^${hallkeep.address}/sign-in\\?request=`));
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();
    await page.goto(`${app.address}/?page=second`);
    await expect(page.getByText("Hello Robin Vega, on the second page.")).toBeVisible();
  });
});

test("with the longest titles there can be, the passkey is still on a phone's first screen", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withApp(hallkeep, page, async (app) => {
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
    // As long as a title can be, with words and in letters that are read from right to left.
    const long = (words: string) => `${words} `.repeat(30).slice(0, 199).trim();
    const titles = [
      // As long as is said again beside the line, and then as long as a title can be.
      ["Northwind Dental and Oral Surgery", "Appointment Notes for Every Chair"],
      [long("Northwind Dental and Oral Surgery"), long("Appointment Notes for Every Chair")],
      [long("מרפאת שיניים בעמק הנהר התחתון"), long("يومية العيادة والسجلات")],
    ];
    await page.setViewportSize({ width: 360, height: 740 });
    // With all the links that there can be, which stand above the last line, and the longest line.
    const words = "Welcome back to the practice. ".repeat(4).slice(0, 120).trim();
    await hallkeep.database`INSERT INTO looks
      (organization_id, line, help_address, terms_address, privacy_address)
      SELECT id, ${words}, 'https://example.com/help', 'https://example.com/terms',
        'https://example.com/privacy' FROM organizations`;
    for (const [at, [organization, title]] of titles.entries()) {
      await hallkeep.database`UPDATE organizations SET title = ${organization}`;
      await hallkeep.database`UPDATE apps SET title = ${title}`;
      await page.goto(app.address);
      // The last line says where this is and then both whole, whatever is cut short above it.
      const { host } = new URL(hallkeep.address);
      await expect(page.locator(".line")).toHaveText(
        `This is the sign-in at ${host}. It is for ${title}, an app of ${organization}.`,
      );
      await expect(page.locator(".quoted blockquote")).toHaveText(words);
      await shot(page, `line-${at}`);
      const button = await page.getByRole("button", { name: "Use your passkey" }).boundingBox();
      // With the longest titles and the longest line at once it is one short scroll.
      expect(button?.y).toBeLessThan((organization?.length ?? 0) > 40 ? 780 : 660);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
      expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    }
  });
});

test("whose words a line of text is, is said by name, also where nothing else names anybody", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withApp(hallkeep, page, async (app) => {
    // Longer than what was once said again beside the line.
    const title = "Northwind Dental and Oral Surgery of Kent";
    await hallkeep.database`UPDATE organizations SET title = ${title}`;
    await hallkeep.database`INSERT INTO looks (organization_id, line)
      SELECT id, 'Lost? Ask your manager.' FROM organizations`;
    hallkeep.run("access", "grant", ...access);
    await anotherOrganization(hallkeep);
    const said = page.locator(".quoted figcaption");
    await page.goto(app.address);
    await expect(said).toContainText(title);
    await page.getByRole("link", { name: "Open it in Southwind" }).click();
    await expect(page.getByText("Hello Robin Vega")).toBeVisible();
    // The page that asks about signing out has no other line that names the organization.
    await page.goto(await app.signOut(false));
    await expect(said).toContainText(title);
  });
});

test("with a look, the sign-in page takes its colour and reads in either theme", async ({
  hallkeep,
  device: _,
  page,
}) => {
  // Six pages, each read for what stands in somebody's way.
  test.setTimeout(120_000);
  await withApp(hallkeep, page, async (app) => {
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
    await hallkeep.database`INSERT INTO looks (organization_id, colour, help_address, terms_address)
      SELECT id, '#000000', 'https://example.com/help', 'https://example.com/terms'
      FROM organizations`;
    await page.setViewportSize({ width: 360, height: 740 });
    // As far from the usual one as a colour can be, and one that glares.
    for (const colour of ["#ffffff", "#000000", "#39ff14"]) {
      await hallkeep.database`UPDATE looks SET colour = ${colour}`;
      for (const colorScheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme });
        await page.goto(app.address);
        const accent = await page.evaluate(() =>
          getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
        );
        expect(accent, colour).toBe(colour);
        await expect(page.getByRole("link", { name: "Terms" })).toHaveAttribute(
          "href",
          "https://example.com/terms",
        );
        await expect(page.getByRole("link", { name: "Privacy" })).toHaveCount(0);
        const button = await page.getByRole("button", { name: "Use your passkey" }).boundingBox();
        expect(button?.y).toBeLessThan(660);
        const found = (await new AxeBuilder({ page }).analyze()).violations;
        expect(found, `${colour} in ${colorScheme}`).toEqual([]);
      }
    }
  });
});

// 240 by 72, for a light screen and for a dark one, and one of 1024 by 64.
const PICTURE = "iVBORw0KGgoAAAANSUhEUgAAAPAAAABIEAIAAAAXPjOeAAAEaUlEQVR42u3dMUhdVwCA4WsplIY3SYhghuIUg4M0Lg5mCQjRMUiQrJoODulcpOgSsndwsLgGkUA3FQJZ4uCikuGhnSRDB0PIJC3dOpwWbtWI8d1zz3nvft8QwsPEe+7wv/POPfe+vsHBpaX5+QKAzHyV+gAAuJhAA2RKoAEyJdAAmRJogEwJNECmBBogUwINkCmBBshUTwW69f6bsW+3w5+pjwWgUz0V6NPv/t7762HqowCoRk8Fuirm4EAOBPoCZuJADr5OfQBnhdnr5YkMPzMxMtQ/3AqvTL25O37vQ/j7THv0ZHyv2CzG/v+vXt18N7A7tvXgcHf/Vnhlp3386ehUjoE89eX/uNFyjkOIZz6OnozvVfX/l8Mt2UA+Mg10OcprG7NDC1t1/va5x+vHK1OXx7q8Ti3oQAzZLXE8bA1Pfr+z1p4dWnhbbKQ5hn/fEtrFUFHMtdb7V6a2T49eH0yUfyZE2eVEIJ4sZtAhc89Ppqef/Fnt8kVVwjLI4sDm5ssb5stAPRLPoEOaf2//NPbL26IoTlKfjs8JbxszH0fHxos7718Uz+7LNBBbsm12Z9LcRcIxW9wAYksQ6O5Nc5lMA7HVGujeSHOZTAPx1BrocBkw9ZCNC+gONV0kDJvn8tyh0bkwrq3W4eT+BRvy6vHH5vIPvy6mPhPQy25PL68+fV7nb4w+gw4f/+u/2aR+YYweeQpUJXqgy0/MaIKmjReIJ2KgmzN3LmvaeIF4Iga6yXPJJo8dqErEQJcfAdo0TR47UJUogQ6LG726Z+MqwthdKgQ6cc1AX75XwQd85wHo3DX3QXtUEEBsUZY4rMA6D0DnogS6yavPzgNQFd/qDZCpjgJtlwJAPB3t4kh98AC9LMoujvANflZgw3koiqIoHp1/S7MTBricNegEpBm4iiiB3npwuLt/K/XQ0iufhxBlaQauzgwaIFNRAr3TPv50dJp6aOk5D0AnogQ6fJAvXSJrnDB2CxpAJyIucTR5JbrJYweqEjHQTf6A3+SxA1WJfpFw7vH68cpU6mHWp2njBeKJHuimzSXDeK0+A52LGOjyzt8mzCvDGKUZqMo1b/X+UtunR68PJl7dfPdzL94CHvZsbJ8erR48SnUMt6eXV58+T30mgCrVeqPK4sDm5ssbqYdsXEB3qDXQ4eP/nZEXe8/upx54NcJYLGsAMSS41bs3Mi3NQGzJnsXRvZmWZqAeyQJdfj5ySF7Ot4aHY5NmoE417eIoK6e5HLsfi9/21oqt1uHk/tTaxuzQwlbqk1MU/22eK+/Q+NzxA1Srb3BwaWl+PvVhnBUiODEy1D/cqj/WIcpuOQHSyjTQZeVYT725O37vQ7U7qcPyRXi8kSgD+eiCQJ9XTnZ45SrhLoc4vCLHQM66MtAATdBTX3l1/puzq/15gDr1VKC/dLHC4gaQs+wCbVYLEGQX6Niz2vAG4G0AyF+CG1XSsqwBdIvsZtAABAINkCmBBsiUQANkSqABMiXQAJkSaIBM/QOz5mHsFLIMrgAAAABJRU5ErkJggg==";
const DARK = "iVBORw0KGgoAAAANSUhEUgAAAPAAAABIEAIAAAAXPjOeAAADqElEQVR42u3dMWuTQRgHcCPSPR+gBUsGJwe3TiVTTCr9GgVFOnSxWzZdOhSp0K8hNjFT6eTm4ORUwX6LLnW4JWAVMe+99+S93296odA8zw1/Lndv7nr9QX/QHzwAIJiHpQsA4H4CGiAoAQ0QlIAGCEpAAwQloAGCEtAAQQlogKAENEBQAhogKAENEJSABghKQAME9ah0Af9vf2d/58X39Lx3tXc1OUzP45PxyfNh71nvWe/p3de7r3ff5kfzo8+X6a8Xuxe7s9P0/PHLxy+fnpTuA+B+vXU5bjTFcQriyeXkcnzY1H+eDWfD+WkKbpENxBE6oFMon03Ppu+v2/zcV9NX09fbwhooK1xAlwrlPxHWQCmBAvr89vz2w6jZ5YumpGWQg42DjZeL0rUAtQgR0D/f/nx7/S5t65UekL9JW45bx1vH229K1wJ0X+GAvlncLH7MSg/C/9gcbY4eT0pXAXRZsfeg1zeau1E/EF+BgE4LGqUb1wsQXasBnbYB4681/7vUS+qrdC1A17S0Bh3t5bkcyr6QZ8kFcmt/56mlGXS3o7meHoE2ZQ/o5RMzalBbv0A+2QO6tnllbf0C+WQM6JrnkjX3DjQlY0AvHwFam5p7B5qSMaBjnqrRjpp7B5qSJaB9wTcOwOpceQUQVJaAtgJrHIDVmUEDBJUloNO1raVbK884AKvIEtBdOg7JOAClZAnodPNI6dbKMw7AKrIE9PxofvT5snRr5RkHYBU2CQGCyhLQF7sXu7PT0q2VZxyAVZhBAwSVJaBL3SoSjXEAVpFxBj0bzobzSr/g19w70JSMAV3zCmzNvQNNyRjQNX/Br7l3oCnZNwnTXdel22xPbf0C+WQP6NrmkrX1C+TT0mt2Ncwra+gRaFOvP+gP+oN2Puz89vz2w6h710GldzYONg42Xi5K1wJ0R6s/VEkR1qUjhFIvohnIodUZ9LKbxc3ix6x0+6vaHG2OHk9KVwF0U7Gfeq97tK17/UB8hc/iSDG3LoseqU7RDLQjxGFJW8dbx9tvIv88OtWW6ixdC1CLEAGdpK22aC+rpXpsAwLtK7ZJ+C/2d/Z3Xnw/m55N31+3+bkplP3kBCgrdEAvS2G9d7V3NTls9k3qtHyRjjcSykAcaxPQv0uRnZ5TcKfn8cn45Pkw3aidtvWW7wZcPmdOHAORrXFAA3RboE1CAJYJaICgBDRAUAIaICgBDRCUgAYISkADBCWgAYIS0ABBCWiAoAQ0QFACGiCoXybjh7IGTeTLAAAAAElFTkSuQmCC";
const WIDE = "iVBORw0KGgoAAAANSUhEUgAABAAAAABAAQMAAAC+xJe/AAAAA1BMVEUaf2RUs9sEAAAAHklEQVRo3u3BAQEAAACCIP+vbkhAAQAAAAAAAADvBiBAAAG/g+AuAAAAAElFTkSuQmCC";
const TALL = "iVBORw0KGgoAAAANSUhEUgAAAFoAAADwCAMAAAC38YO4AAAAA1BMVEUaf2RUs9sEAAAALElEQVR42u3BAQ0AAADCoPdPbQ43oAAAAAAAAAAAAAAAAAAAAAAAAAAAAD4MVVAAATLyqiYAAAAASUVORK5CYII=";

test("with a picture, the sign-in page shows it, and on a phone the answer stays near", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(120_000);
  await withApp(hallkeep, page, async (app) => {
    const organization = `${hallkeep.address}/api/v1/organizations/northwind-dental`;
    const send = async (part: string, picture: string, headers: Record<string, string>) => {
      const answer = await page.request.put(`${organization}/look/${part}`, {
        headers: { "content-type": "image/png", ...headers },
        data: Buffer.from(picture, "base64"),
      });
      expect(answer.ok(), await answer.text()).toBe(true);
      return answer.json();
    };
    const own = { origin: hallkeep.address };
    await send("picture", PICTURE, own);
    await send("picture-dark", DARK, own);

    // An agent asks to change one, and whoever answers sees both.
    const key = await ask<{ secret: string }>(page, hallkeep, "POST", "/keys", {
      agent: "helper-agent",
      role: "admin",
      expires_in_days: 5,
    });
    const agents = await page.request.put(`${organization}/look/picture`, {
      headers: { "content-type": "image/png", authorization: `Bearer ${key.secret}` },
      data: Buffer.from(WIDE, "base64"),
    });
    expect(agents.status(), await agents.text()).toBe(202);
    const { approval } = await agents.json();
    const drawn = (one: Element) => (one as HTMLImageElement).naturalWidth;
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 740 });
      await page.goto(approval.page);
      const now = page.getByRole("img", { name: "The picture that is shown now", exact: true });
      const then = page.getByRole("img", { name: "The picture that would be shown", exact: true });
      await expect.poll(() => now.evaluate(drawn)).toBe(240);
      await expect.poll(() => then.evaluate(drawn)).toBe(1024);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      // Neither is wider than the box that it stands in.
      for (const one of [now, then]) {
        const spills = await one.evaluate((image) => {
          const box = image.parentElement?.getBoundingClientRect();
          return image.getBoundingClientRect().right > (box?.right ?? 0);
        });
        expect(spills, `${width}`).toBe(false);
        // A yes shows the picture as every screen will: on the light ground and on the dark one, and
        // on a phone as large as on a desk.
        const grounds = await one
          .locator("xpath=ancestor::dd")
          .locator(".shown")
          .evaluateAll((all) => all.map((box) => getComputedStyle(box).colorScheme));
        expect(grounds, `${width}`).toEqual(["light", "dark"]);
        expect((await one.boundingBox())?.width, `${width}`).toBeCloseTo(240, 0);
      }
      // Also for whoever has a screen that forces its own colours.
      await page.emulateMedia({ forcedColors: "active" });
      const forced = await then
        .locator("xpath=ancestor::dd")
        .locator(".shown")
        .evaluateAll((all) => all.map((box) => getComputedStyle(box).backgroundColor));
      expect(new Set(forced).size, `${width}, colours forced`).toBe(2);
      await page.emulateMedia({ forcedColors: "none" });
      expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
      await shot(page, `approval-${width}`);
    }

    await page.goto(`${hallkeep.address}/apps`);
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
    const long = (words: string) => `${words} `.repeat(30).slice(0, 199).trim();
    for (const titles of ["short", "long"]) {
      if (titles === "long") {
        await hallkeep.database`UPDATE organizations
          SET title = ${long("Northwind Dental and Oral Surgery")}`;
        await hallkeep.database`UPDATE apps
          SET title = ${long("Appointment Notes for Every Chair")}`;
        await hallkeep.database`UPDATE looks SET help_address = 'https://example.com/help'`;
      }
      for (const colorScheme of ["light", "dark"] as const) {
        for (const width of [360, 1440]) {
          await page.emulateMedia({ colorScheme });
          await page.setViewportSize({ width, height: 740 });
          await page.goto(app.address);
          const picture = page.locator("img.look-picture");
          await expect.poll(() => picture.evaluate(drawn)).toBe(240);
          const shown = await picture.evaluate((one) => (one as HTMLImageElement).currentSrc);
          const sources = await page.locator("picture source").getAttribute("srcset");
          expect(shown.endsWith(sources ?? "-"), `${colorScheme} ${shown}`).toBe(
            colorScheme === "dark",
          );
          const box = await picture.boundingBox();
          expect(box?.height).toBeLessThanOrEqual(width === 360 ? 40 : 72);
          expect(box?.width).toBeLessThanOrEqual(width === 360 ? 144 : 240);
          const button = await page.getByRole("button", { name: "Use your passkey" }).boundingBox();
          expect(button?.y).toBeLessThan(660);
          expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
          expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
          await shot(page, `sign-in-${titles}-${width}-${colorScheme}`);
        }
      }
    }

    // Whatever shape it has, neither side of it is squeezed, and on a phone the name is next to it.
    // With a short name again: a long one is cut short here on purpose.
    await hallkeep.database`UPDATE organizations SET title = 'Northwind Dental'`;
    await page.emulateMedia({ colorScheme: "light" });
    await page.setViewportSize({ width: 360, height: 740 });
    await page.goto(`${hallkeep.address}/apps`);
    for (const [made, wide, high] of [
      [TALL, 90, 240],
      [WIDE, 1024, 64],
    ] as const) {
      await hallkeep.agentsWaitForNobody();
      await send("picture", made, { authorization: `Bearer ${key.secret}` });
      await page.goto(app.address);
      const picture = page.locator("img.look-picture");
      await expect.poll(() => picture.evaluate(drawn)).toBe(wide);
      const box = (await picture.boundingBox()) ?? { x: 0, width: 0, height: 0 };
      expect(box.width / box.height / (wide / high)).toBeCloseTo(1, 1);
      const name = await page.locator(".brand .place").boundingBox();
      expect((name?.x ?? 0) - box.x - box.width).toBeLessThanOrEqual(16);
      await shot(page, `sign-in-${wide}x${high}`);
      // Zoomed in, the name goes under the picture where no room is left beside it.
      await page.setViewportSize({ width: 180, height: 740 });
      const cut = await page
        .locator(".brand .place")
        .evaluate((place) => place.scrollWidth > place.clientWidth || place.scrollHeight > place.clientHeight);
      expect(cut, `${wide}x${high}`).toBe(false);
      await shot(page, `zoomed-${wide}x${high}`);
      await page.setViewportSize({ width: 360, height: 740 });
    }
  });
});

// Whoever may change an app chooses its links and can send anybody to sign out by way of it, so a page
// that names Hallkeep alone has none of them.
test("nobody is led away from a page that names Hallkeep alone", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  await withApp(hallkeep, page, async () => {
    await hallkeep.database`INSERT INTO looks (organization_id, app_id, colour, help_address)
      SELECT organization_id, id, '#1a7f64', 'https://help.elsewhere.example/' FROM apps`;
    await hallkeep.database`INSERT INTO pictures (organization_id, hash, png, width, height)
      SELECT organization_id, sha256(''::bytea), ''::bytea, 1, 1 FROM apps`;
    await hallkeep.database`UPDATE looks SET picture = sha256(''::bytea)`;
    const [app] = await hallkeep.database`SELECT id FROM apps`;
    const other = await (await browser.newContext()).newPage();
    await other.goto(`${hallkeep.address}/oauth/sign-out?client_id=${app?.id}`);
    await expect(other.getByRole("heading", { level: 1 })).toHaveText("You are signed out");
    await expect(other.locator(".links a")).toHaveCount(0);
    await expect(other.locator("img")).toHaveCount(0);
  });
});

test("no title can pass for Hallkeep's own words in the last line", async ({
  hallkeep,
  device: _,
  page,
}) => {
  // Ten pages.
  test.setTimeout(120_000);
  await withApp(hallkeep, page, async (app) => {
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByText("You are signed out of Hallkeep.")).toBeVisible();
    // Letters of mathematics: Chromium and WebKit on a Mac draw them thin, whatever weight is asked for.
    const thin = (words: string) =>
      words.replace(/[a-z]/g, (one) => String.fromCodePoint(0x1d5ba + one.charCodeAt(0) - 97));
    const { host } = new URL(hallkeep.address);
    const forged = `Notes. ${thin("this is the sign-in at")} ${host}. ${thin("it is for")} Notes, ${thin("an app of")} Northwind Dental`;
    await hallkeep.database`UPDATE organizations SET title = 'Southwind'`;
    await hallkeep.database`UPDATE apps SET title = ${forged}`;
    const line = page.locator(".line");
    // So a title is set apart by what is drawn around the letters, and not by the letters alone.
    const around = (one: Element) => {
      const { backgroundColor, outlineStyle, outlineColor } = getComputedStyle(one);
      // Clear is any colour of which nothing shows: where colours are forced it need not be black.
      const seen = (colour: string) => !/^rgba\(.*, 0\)$/.test(colour);
      return {
        ground: seen(backgroundColor),
        edge: outlineStyle !== "none" && seen(outlineColor),
      };
    };
    for (const forcedColors of ["none", "active"] as const) {
      await page.emulateMedia({ forcedColors });
      await page.goto(app.address);
      for (const theirs of [forged, "Southwind"]) {
        const it = line.locator("bdi", { hasText: theirs }).last();
        // Where the colours are forced a ground is dropped.
        const drawn = forcedColors === "active" ? { edge: true } : { ground: true };
        expect(await it.evaluate(around), `forced colours: ${forcedColors}`).toMatchObject(drawn);
      }
      // The address is not somebody else's words.
      expect(await line.locator("bdi").first().evaluate(around)).toEqual({
        ground: false,
        edge: false,
      });
    }

    // A colour that an organization chooses leaves the words of the line, and the grounds of the
    // titles, as they are without one.
    const painted = () =>
      page.locator("body").evaluate((body) =>
        [body, ...body.querySelectorAll(".line, .line bdi")].map((one) => {
          const { color, backgroundColor, boxShadow } = getComputedStyle(one);
          return `${color} ${backgroundColor} ${boxShadow}`;
        }),
      );
    await page.emulateMedia({ forcedColors: "none" });
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme });
      await hallkeep.database`DELETE FROM looks`;
      await page.goto(app.address);
      const without = await painted();
      for (const colour of ["#ffffff", "#000000", "#39ff14"]) {
        await hallkeep.database`INSERT INTO looks (organization_id, colour)
          SELECT id, ${colour} FROM organizations
          ON CONFLICT (organization_id, app_id) DO UPDATE SET colour = excluded.colour`;
        await page.goto(app.address);
        const accent = await page.evaluate(() =>
          getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
        );
        expect(accent).toBe(colour);
        expect(await painted(), `${colour} in ${colorScheme}`).toEqual(without);
      }
    }
  });
});

test("tabs opened at once each end where they were going", async ({
  hallkeep,
  device,
  page,
  context,
}) => {
  await withApp(hallkeep, page, async (app) => {
    hallkeep.run("access", "grant", ...access);
    // As when a browser that knows nothing of Hallkeep opens the tabs of last time.
    await context.clearCookies();
    const other = await context.newPage();
    await Promise.all([
      page.goto(`${app.address}/?page=first`),
      other.goto(`${app.address}/?page=second`),
    ]);
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();
    await device.giveAll(await Device.in(context, other));
    await other.getByRole("button", { name: "Use your passkey" }).click();
    await expect(other.getByText("Hello Robin Vega, on the second page.")).toBeVisible();
    const left = (await context.cookies()).filter(({ name }) => name.includes("hk_browser_"));
    expect(left).toEqual([]);
  });
});

test("someone without access is told so, and gets in once they have it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withApp(hallkeep, page, async (app) => {
    await page.goto(app.address);
    await expect(page).toHaveURL(new RegExp(`^${hallkeep.address}/no-access\\?request=`));
    await expect(page.getByText("Robin Vega").first()).toBeVisible();
    hallkeep.run("access", "grant", ...access);
    await page.reload();
    await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();
  });
});

test("signing out in an app signs out of Hallkeep, and asks when the app does not say who", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await withApp(hallkeep, page, async (app) => {
    hallkeep.run("access", "grant", ...access);
    await page.goto(app.address);
    await page.goto(await app.signOut(true));
    await expect(page.getByText("Bye.")).toBeVisible();

    await page.goto(app.address);
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Hello Robin Vega")).toBeVisible();
    await page.goto(await app.signOut(false));
    await page.getByRole("link", { name: "No, stay signed in" }).click();
    await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
    await page.goto(await app.signOut(false));
    await page.getByRole("button", { name: "Yes, sign me out" }).click();
    await page.getByRole("link", { name: "Go back to Wiki" }).click();
    await expect(page.getByText("Bye.")).toBeVisible();
    await page.goto(`${hallkeep.address}/apps`);
    await expect(page.getByRole("button", { name: "Use your passkey" })).toBeVisible();
  });
});

async function fits(page: Page, where: string) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations, where).toEqual([]);
  const over = await page.evaluate(
    () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
  );
  expect(over, where).toBe(0);
  await byKeyboard(page, where);
  if (process.env.SHOTS === undefined) return;
  const { width } = page.viewportSize() ?? { width: 0 };
  const dark = await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches);
  const name = where.replaceAll(" ", "-");
  await page.screenshot({
    path: `shots/${name}-${width}-${dark ? "dark" : "light"}.png`,
    fullPage: true,
  });
}

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`the pages on the way to an app at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: 800 });
      await withApp(hallkeep, page, async (app) => {
        const asks = `${hallkeep.address}/oauth/authorize`;
        await page.goto(`${asks}?client_id=none`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Hallkeep does not know this app",
        );
        await fits(page, "app unknown");
        const [{ client_id }] = await hallkeep.database`SELECT client_id FROM oidc_connections`;
        await page.goto(`${asks}?client_id=${client_id}&redirect_uri=https://example.com/`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "This app cannot sign you in yet",
        );
        await expect(page.getByText("example.com")).toHaveCount(0);
        await fits(page, "app address");
        await page.goto(`${hallkeep.address}/oauth/continue?request=none`);
        await fits(page, "request over");
        const tries = `${hallkeep.address}/oauth/try?client_id=${client_id}`;
        await page.goto(tries);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Wiki does not open for you yet",
        );
        await fits(page, "trial");
        await page.goto(`${tries}&redirect_uri=${encodeURIComponent(`${app.address}/Callback/`)}`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Wiki is not set up right yet",
        );
        await fits(page, "trial of a wrong address");

        await page.goto(app.address);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "You do not have access to Wiki",
        );
        await fits(page, "no access");

        hallkeep.run("access", "grant", ...access);
        await page.goto(`${hallkeep.address}/apps`);
        await expect(page.getByText("Wiki", { exact: true })).toBeVisible();
        await fits(page, "my apps");
        await anotherOrganization(hallkeep);
        await page.goto(app.address);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Where do you want to open Wiki?",
        );
        await fits(page, "choose");
        await page.getByRole("link", { name: "Open it in Southwind" }).click();
        await expect(page.getByText("Hello Robin Vega, on the first page.")).toBeVisible();

        await page.goto(`${hallkeep.address}/oauth/sign-out?id_token_hint=none`);
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "The app could not sign you out here",
        );
        await fits(page, "sign out wrong");
        await page.goto(await app.signOut(false));
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(
          "Do you want to sign out?",
        );
        await fits(page, "sign out");
        await page.getByRole("button", { name: "Yes, sign me out" }).click();
        await expect(page.getByRole("heading", { level: 1 })).toHaveText("You are signed out");
        await fits(page, "signed out");
      });
    });
  }
}
