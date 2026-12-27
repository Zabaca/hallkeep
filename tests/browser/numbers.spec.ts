// What waiting costs: the console on a slow phone, and with 5,000 people. Each number is printed; a
// bound is several times what was measured, so that only a gross loss of speed fails.

import type { CDPSession, Page } from "@playwright/test";
import { addPeople, ask, northwind, title } from "./console.ts";
import { expect, test } from "./hallkeep.ts";

/** A mid-range phone on a slow mobile network, as Lighthouse takes one. TLS is not in it. */
async function slowPhone(page: Page): Promise<CDPSession> {
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("Network.enable");
  await devtools.send("Network.emulateNetworkConditions", {
    offline: false,
    latency: 150,
    downloadThroughput: 1_600_000 / 8,
    uploadThroughput: 750_000 / 8,
  });
  await devtools.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  await page.setViewportSize({ width: 360, height: 740 });
  return devtools;
}

async function took(what: () => Promise<unknown>): Promise<number> {
  const begun = Date.now();
  await what();
  return Date.now() - begun;
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(1)} s`;

test("the first load and 5,000 people, on a slow phone", async ({
  hallkeep,
  device: _,
  page,
  browser,
}) => {
  test.setTimeout(180_000);
  const { home, groups } = await northwind(hallkeep, page);
  const devtools = await slowPhone(page);
  let bytes = 0;
  devtools.on("Network.loadingFinished", (one) => {
    bytes += one.encodedDataLength;
  });
  const log = page.locator(".log li").first();
  const open = async (what: string, address: string, ready: () => Promise<unknown>) => {
    bytes = 0;
    const ms = await took(async () => {
      await page.goto(address, { waitUntil: "commit" });
      await ready();
    });
    const painted = await page.evaluate(
      () => performance.getEntriesByName("first-contentful-paint")[0]?.startTime ?? 0,
    );
    const kilobytes = Math.round(bytes / 1024);
    console.log(`${what}: ${seconds(ms)}, painted after ${seconds(painted)}, ${kilobytes} KB`);
    return ms;
  };

  await devtools.send("Network.clearBrowserCache");
  const cold = await open("Home, nothing kept", home, () => expect(log).toBeVisible());
  expect(cold).toBeLessThan(20_000);
  const warm = await open("Home, again", home, () => expect(log).toBeVisible());
  expect(warm).toBeLessThan(15_000);

  // What somebody meets first who is not signed in: a page from the server, with no console in it.
  const stranger = await (await browser.newContext()).newPage();
  await slowPhone(stranger);
  const door = await took(async () => {
    await stranger.goto(`${hallkeep.address}/sign-in`);
    await expect(stranger.getByRole("button", { name: "Use your passkey" })).toBeVisible();
  });
  console.log(`The sign-in page, nothing kept: ${seconds(door)}`);
  expect(door).toBeLessThan(10_000);
  await stranger.context().close();

  // 5,000 more, all of them in one group, and counted as Postgres does it by itself in time.
  await addPeople(
    hallkeep,
    Array.from({ length: 5000 }, (_none, at) => ({
      name: `Member Number${at}`,
      address: `n${at}@example.com`,
    })),
  );
  await hallkeep.database`INSERT INTO group_members (organization_id, group_id, membership_id)
    SELECT organization_id, ${groups.get("everyone") as string}, id FROM memberships
    WHERE name LIKE 'Member %'`;
  await hallkeep.database`ANALYZE`;

  await open("Home with 5,000 people", home, () => expect(log).toBeVisible());
  const rows = page.getByRole("list", { name: "People" }).getByRole("listitem");
  const list = await open("People, 5,000 of them", `${home}/people`, () =>
    expect(rows).toHaveCount(50),
  );
  expect(list).toBeLessThan(20_000);
  const more = await took(async () => {
    await page.getByRole("button", { name: "Show what came before" }).click();
    await expect(rows).toHaveCount(100);
  });
  console.log(`50 more of them: ${seconds(more)}`);
  const found = await took(async () => {
    await page.getByLabel("Find by name or address").fill("number4777");
    await expect(title(page)).toHaveText("1 person found");
  });
  console.log(`one of them found by name: ${seconds(found)}`);
  expect(found).toBeLessThan(10_000);
  const group = await open(
    "A group of 5,000",
    `${home}/groups?open=group.${groups.get("everyone")}`,
    () => expect(page.getByText(/5,00\d people in it/)).toBeVisible(),
  );
  expect(group).toBeLessThan(20_000);

  const { items } = await ask<{ items: { id: string; name: string }[] }>(
    page,
    hallkeep,
    "GET",
    "/apps?limit=10",
  );
  const app = items[0]?.id as string;
  await ask(page, hallkeep, "POST", "/access", { app, group: groups.get("everyone") });
  const open5000 = await open("An app open to them", `${home}/apps?open=app.${app}`, () =>
    expect(page.getByRole("region", { name: "Who can use it" })).toContainText("More than 200 people"),
  );
  expect(open5000).toBeLessThan(20_000);

  await page.goto(home);
  await expect(log).toBeVisible();
  await page.getByRole("button", { name: /^Find/ }).or(page.getByRole("combobox")).first().click();
  const line = await took(async () => {
    await page.getByRole("combobox").pressSequentially("number4321");
    await expect(page.getByRole("option", { name: /Member Number4321/ })).toBeVisible();
  });
  console.log(`one of them found from the line at the top, typing included: ${seconds(line)}`);
  expect(line).toBeLessThan(15_000);
});
