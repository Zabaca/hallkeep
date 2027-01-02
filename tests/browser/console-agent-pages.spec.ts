// The pages of agents: the list, one agent beside it, adding one, and what ends with it.

import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import type { Page } from "@playwright/test";
import { ask, beside, held, northwind, title } from "./console.ts";
import { expect, type Hallkeep, setUp, test } from "./hallkeep.ts";

const program = fileURLToPath(new URL("../../target/debug/hallkeep", import.meta.url));

interface Key {
  id: string;
  agent: { id: string; name: string };
  state: "works" | "ended" | "expired";
  apps: { name: string }[] | null;
  read_only: boolean;
}

const keysOf = async (page: Page, hallkeep: Hallkeep, agent: string) =>
  (await ask<{ items: Key[] }>(page, hallkeep, "GET", "/keys?limit=200")).items.filter(
    (key) => key.agent.name === agent,
  );

/** Makes an agent with a key, as whoever is signed in, and gives the key and the agent's id. */
const agentWith = async (page: Page, hallkeep: Hallkeep, agent: string, role = "admin") => {
  const made = await ask<{ id: string; secret: string; agent: { id: string } }>(
    page,
    hallkeep,
    "POST",
    "/keys",
    { agent, role },
  );
  return { key: made.secret, id: made.agent.id, keyId: made.id };
};

/** What the agent does with its key. */
const byAgent = (hallkeep: Hallkeep, key: string, path: string, data: object) =>
  fetch(`${hallkeep.address}/api/v1/organizations/northwind-dental${path}`, {
    method: "POST",
    headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
    body: JSON.stringify(data),
  });

/** A key that has run out. No key is changed but to end it, so the rule that says so stands aside. */
const ranOut = async (hallkeep: Hallkeep, agent: string) => {
  await hallkeep.database.begin(async (sql) => {
    await sql.unsafe("ALTER TABLE keys DISABLE TRIGGER USER");
    await sql`
      UPDATE keys SET created_at = now() - interval '2 days', expires_at = now() - interval '1 day'
      WHERE agent_id = (SELECT id FROM agents WHERE name = ${agent})`;
    await sql.unsafe("ALTER TABLE keys ENABLE TRIGGER USER");
  });
};

const list = (page: Page) => page.getByRole("list", { name: "Agents" });
const add = (page: Page) => page.getByRole("button", { name: "Add an agent" }).first();
const submit = (page: Page) => beside(page).getByRole("button", { name: "Add the agent" });
const name = (page: Page) => beside(page).getByRole("textbox", { name: "Name" });
/** What stands first and large once a key is made: the line to paste, which holds the key. */
const secret = (page: Page) => beside(page).locator(".secret-value.first code");
const working = async (page: Page, hallkeep: Hallkeep, agent: string) =>
  (await keysOf(page, hallkeep, agent)).map((key) => key.state).sort();
const kept = (page: Page) => beside(page).getByRole("button", { name: "I have saved it" });

test("an agent is added: it only reads unless chosen, and what is shown works as pasted", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/agents`);
  await expect(page.getByText("No agent yet")).toBeVisible();
  await add(page).click();
  await expect(beside(page).getByRole("radio", { name: "Only reads" })).toBeChecked();

  // Nothing is added without a name.
  await submit(page).click();
  await expect(beside(page)).toContainText("Give it a name with a letter or a digit in it.");
  await name(page).fill("Deploy Agent");
  await expect(beside(page)).toContainText("It will be called deploy-agent.");
  await submit(page).click();

  const line = await secret(page).innerText();
  // The one thing that most need stands first, and the rest is one press away.
  await expect(beside(page).getByText("The key alone")).toBeHidden();
  await beside(page).getByText("Other ways").click();
  const key = await beside(page).locator(".other-ways code").first().innerText();
  expect(key).toMatch(/^hk_key_/);
  await expect(beside(page)).toContainText("The key works until");
  await expect(beside(page)).toContainText(hallkeep.address);
  await expect(beside(page).getByRole("link", { name: "the description for programmers" })).toHaveAttribute(
    "href",
    "/api/openapi.json",
  );
  expect(line).toBe(`export HALLKEEP_SERVER=${hallkeep.address} HALLKEEP_KEY=${key}`);
  // Pasted into a shell of its own, with nothing else set, it says who it is.
  const { stdout } = await promisify(execFile)("sh", ["-c", `${line}\n"${program}" whoami`], {
    env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "" },
  });
  expect(stdout).toContain("deploy-agent");

  await expect(beside(page)).toContainText("put HALLKEEP_SERVER and HALLKEEP_KEY into that file instead.");
  await kept(page).click();
  await expect(page.getByText("deploy-agent was added")).toBeAttached();
  await expect(title(page)).toHaveText("deploy-agent");
  const agent = beside(page);
  await expect(agent).toContainText("Reads everything, and changes nothing.");
  // Noted no more often than every few minutes, so not said to the minute.
  await expect(agent).toContainText("Last used in the last 10 minutes.");
  await expect(agent).toContainText("Its key works until");
  await expect(agent).not.toContainText(key);
  await expect(list(page).getByRole("listitem")).toHaveCount(1);
  await expect(list(page)).toContainText("Only reads");

  // The same words find it from the line at the top.
  await page.goto(`${hallkeep.address}/console/northwind-dental`);
  await page.getByRole("combobox").fill("deploy");
  await page.getByRole("option", { name: /deploy-agent/ }).click();
  await expect(title(page)).toHaveText("deploy-agent");
});

test("what it did stands before what it may do, and leads to the log", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await hallkeep.agentsWaitForNobody();
  const { key, id } = await agentWith(page, hallkeep, "deploy");

  await page.goto(`${home}/agents?open=agent.${id}`);
  await expect(beside(page)).toContainText("Nothing yet.");
  await expect(beside(page)).toContainText("The key it has now has not been used yet.");
  const made = await byAgent(hallkeep, key, "/groups", { name: "night", title: "Night shift" });
  expect(made.status, await made.text()).toBe(201);
  await page.reload();
  const headings = beside(page).getByRole("heading", { level: 2 });
  await expect(headings).toHaveText(["What it did", "What it may do", "End this agent"]);
  await expect(beside(page)).toContainText(/added the group .*Night shift/);
  await expect(beside(page)).toContainText("Changes everything but who is an owner.");
  await expect(beside(page)).toContainText(
    "Waiting for a yes is turned off, so it does most risky things at once.",
  );
  await beside(page).getByText("What waits all the same").click();
  await expect(beside(page)).toContainText("Setting or taking back the date on which somebody leaves");
  await expect(beside(page)).toContainText("Saying yes to what would be done with an app’s accounts");
  await expect(beside(page)).toContainText("This list is not complete");
  await beside(page).getByRole("link", { name: "All that it did" }).click();
  await expect(page).toHaveURL(new RegExp(`/audit-log\\?who=agent\\.${id}$`));
  await expect(page.getByText(/added the group/)).toBeVisible();
  await expect(page.getByText(/added the agent/)).toHaveCount(0);
});

test("what waits is listed where an agent that changes things is added", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  await page.goto(`${home}/agents?open=new-agent`);
  const what = beside(page).getByText("What waits for a yes");
  await expect(beside(page).getByRole("radio", { name: "Only reads" })).toBeChecked();
  await expect(what).toHaveCount(0);
  await beside(page).getByRole("radio", { name: /^Changes things/ }).check();
  await what.click();
  await expect(beside(page)).toContainText("Making somebody an owner or an admin");
  await expect(beside(page)).toContainText("Changing somebody’s address, or starting a recovery");
  await expect(beside(page)).toContainText(
    "For an app that more than ten people have, or that another organization uses: a change that stops",
  );
  await expect(beside(page)).toContainText("Signing with another SAML key for an app that anybody was given");
  await expect(beside(page)).toContainText("This list is not complete");
  // So the limit of ten is of a new secret too: one person has Grafana, and it waits for nobody.
  const { key } = await agentWith(page, hallkeep, "deploy");
  const secret = await byAgent(hallkeep, key, `/apps/${apps.get("grafana")}/secret`, {});
  expect(secret.status, await secret.text()).toBe(200);
  // Which apps is chosen above the button that makes the key, like all else.
  const advanced = await beside(page).getByText("Advanced").boundingBox();
  const button = await submit(page).boundingBox();
  expect(advanced?.y).toBeLessThan(button?.y ?? 0);
  await held(page, "agent-what-waits", "1440");
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark" });
  await held(page, "agent-what-waits", "360-dark", true);
});

test("what became of what an agent asked for stands beside the asking", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, people } = await northwind(hallkeep, page);
  const { key, id } = await agentWith(page, hallkeep, "deploy");
  const role = { role: "admin" };
  const asked = await byAgent(hallkeep, key, `/people/${people.get("Ana Duarte")}/roles`, role);
  expect(asked.status).toBe(202);
  const { approval } = await asked.json();
  const line = /asked to make Ana Duarte an admin\. /;

  await page.goto(`${home}/agents?open=agent.${id}`);
  await expect(beside(page)).toContainText(new RegExp(`${line.source}Still waiting`));
  await page.goto(approval.page);
  await page.getByRole("button", { name: /^No/ }).click();
  await expect(page.getByText(/said no just now/)).toBeVisible();
  await page.goto(`${home}/agents?open=agent.${id}`);
  await expect(beside(page)).toContainText(new RegExp(`${line.source}You said no`));
  await page.setViewportSize({ width: 360, height: 780 });
  await page.emulateMedia({ colorScheme: "dark" });
  await beside(page).getByText("What waits for a yes").click();
  await held(page, "agent-answered", "360-dark", true);
});

test("a key can be for some apps only and for a short time", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  await page.goto(`${home}/agents?open=new-agent`);
  await name(page).fill("grafana-keeper");
  await beside(page).getByRole("radio", { name: /^Changes things/ }).check();
  await expect(beside(page)).toContainText("What is risky waits until a person says yes.");
  // How long and for which apps stand above the button, before anything is pressed.
  await expect(beside(page)).toContainText(/The key works until .*, for every app\./);
  await beside(page).getByText("Advanced").click();
  await beside(page).getByRole("checkbox", { name: "Grafana" }).check();
  await expect(beside(page)).toContainText(/The key works until .*, for 1 app\./);
  await beside(page).getByRole("button", { name: "Change how long" }).click();
  await beside(page).getByRole("radio", { name: "7 days" }).check();
  await submit(page).click();
  await expect(secret(page)).toBeVisible();
  await kept(page).click();

  await expect(beside(page)).toContainText("It changes only these apps:");
  await expect(beside(page)).toContainText("It reads all the rest.");
  await expect(beside(page)).toContainText("Make a new one before then.");
  await expect(beside(page)).toContainText("What is risky waits until a person says yes.");
  expect((await keysOf(page, hallkeep, "grafana-keeper")).map((k) => k.apps?.[0]?.name)).toEqual([
    "grafana",
  ]);

  // A new key starts as the one before, and the old one goes on.
  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  await expect(beside(page)).toContainText("The key it has now goes on working until you end it.");
  await expect(beside(page)).toContainText("which was for these apps alone:");
  await expect(beside(page)).toContainText("1 not the usual");
  const grafana = beside(page).getByRole("checkbox", { name: "Grafana" });
  await expect(grafana).toBeHidden();
  await beside(page).getByRole("button", { name: "Change the apps" }).click();
  await expect(grafana).toBeChecked();
  await beside(page).getByRole("button", { name: "Change how long" }).click();
  await expect(beside(page).getByRole("radio", { name: "7 days" })).toBeChecked();
  await beside(page).getByRole("button", { name: "Make the key" }).click();
  await expect(secret(page)).toBeVisible();
  await kept(page).click();
  await expect(beside(page)).toContainText("It has 2 keys that work.");

  // One of them is ended on its own. With two that work, neither is folded away.
  await expect(beside(page).getByText("Advanced")).toHaveCount(0);
  await expect(beside(page)).toContainText(/Key made today at \d\d:\d\d, the newest/);
  await beside(page).getByRole("button", { name: "End this key" }).first().click();
  await expect(page.getByRole("alertdialog")).toContainText(
    /End (the key made|the newest key, made) today at \d\d:\d\d\?/,
  );
  await page.getByRole("button", { name: "End the key" }).click();
  await expect(beside(page).getByRole("heading", { name: /old key/ })).toHaveCount(0);
  await expect(beside(page)).toContainText("Its key works until");
  const states = (await keysOf(page, hallkeep, "grafana-keeper")).map((k) => k.state);
  expect(states.sort()).toEqual(["ended", "works"]);
});

test("a name that an agent has is not given another key", async ({ hallkeep, device: _, page }) => {
  await setUp(hallkeep, page);
  await agentWith(page, hallkeep, "deploy", "auditor");
  await page.goto(`${hallkeep.address}/console/northwind-dental/agents?open=new-agent`);
  await name(page).fill("deploy");
  await submit(page).click();
  await expect(beside(page)).toContainText("There is an agent of that name already");
  await expect(name(page)).toBeFocused();
  expect(await keysOf(page, hallkeep, "deploy")).toHaveLength(1);
});

test("after a new key the old one is the next thing on the page", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const old = await agentWith(page, hallkeep, "deploy");
  await page.goto(`${home}/agents?open=agent.${old.id}`);
  await expect(beside(page).getByRole("heading", { name: /old key/ })).toHaveCount(0);

  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  await beside(page).getByRole("button", { name: "Make the key", exact: true }).click();
  await kept(page).click();

  // Nobody has to know where keys are.
  const first = beside(page).getByRole("heading", { level: 2 }).first();
  await expect(first).toHaveText("The old key still works");
  await expect(beside(page)).toContainText("When deploy has the new one, end the old one.");
  await expect(beside(page)).toContainText(/Made today at \d\d:\d\d, never used\./);
  await beside(page).getByRole("button", { name: "End the old key" }).click();
  await expect(page.getByRole("alertdialog")).toContainText(
    /End the key made today at \d\d:\d\d\?/,
  );
  await page.getByRole("button", { name: "End the key" }).click();
  await expect(first).toHaveText("What it did");
  const keys = await keysOf(page, hallkeep, "deploy");
  expect(keys.map((key) => [key.id === old.keyId, key.state])).toEqual(
    expect.arrayContaining([
      [true, "ended"],
      [false, "works"],
    ]),
  );
});

test("keys that were made to do different things are not told to end", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const { id } = await agentWith(page, hallkeep, "deploy");
  await ask(page, hallkeep, "POST", "/keys", { agent: "deploy", apps: [apps.get("grafana")] });
  await page.goto(`${home}/agents?open=agent.${id}`);
  // Both stand in the open, each with its own way to end it.
  await expect(beside(page).getByRole("button", { name: "End this key" })).toHaveCount(2);
  await expect(beside(page).getByRole("heading", { name: /old.* still work/ })).toHaveCount(0);
});

test("a key that leaked is replaced and ended by one press", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const old = await agentWith(page, hallkeep, "deploy");
  await page.goto(`${home}/agents?open=new-key.${old.id}`);
  const end = beside(page).getByRole("checkbox", { name: /^End the old key at once/ });
  await expect(end).not.toBeChecked();
  await end.check();
  await expect(beside(page)).toContainText("Whatever still uses it stops the moment");
  await beside(page).getByRole("button", { name: "Make the key and end the old one" }).click();
  await expect(secret(page)).toBeVisible();
  await expect(beside(page)).toContainText("The old key is ended.");
  expect(await working(page, hallkeep, "deploy")).toEqual(["ended", "works"]);
  const refused = await byAgent(hallkeep, old.key, "/groups", { name: "night", title: "Night" });
  expect(refused.status).toBe(401);
  await kept(page).click();
  await expect(beside(page).getByRole("heading", { name: /old key/ })).toHaveCount(0);
});

test("a key that cannot be ended is said to work still, and the new one is shown", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const old = await agentWith(page, hallkeep, "deploy");
  await page.route("**/api/v1/organizations/*/keys/*", (route) => route.abort());
  await page.goto(`${home}/agents?open=new-key.${old.id}`);
  await beside(page)
    .getByRole("checkbox", { name: /^End the old key at once/ })
    .check();
  await beside(page).getByRole("button", { name: "Make the key and end the old one" }).click();
  await expect(secret(page)).toBeVisible();
  await expect(beside(page)).toContainText("The old key could not be ended, and may still work.");
  await kept(page).click();
  await expect(beside(page).getByRole("button", { name: "End the old key" })).toBeVisible();
});

test("when the answer with the key is lost, one key works in the end and no more", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  let lose = 0;
  await page.route("**/api/v1/organizations/*/keys", async (route) => {
    if (route.request().method() !== "POST" || lose === 0) return route.continue();
    lose -= 1;
    // Hallkeep does it, and the answer never arrives.
    await route.fetch();
    await route.abort();
  });
  const working = async () =>
    (await keysOf(page, hallkeep, "deploy")).filter((key) => key.state === "works").length;

  await page.goto(`${hallkeep.address}/console/northwind-dental/agents?open=new-agent`);
  await name(page).fill("deploy");
  lose = 1;
  await submit(page).click();
  await expect(beside(page)).toContainText("Try again just as it is.");
  // Also after the page was loaded again, the same is asked and no second one is made.
  await page.reload();
  await expect(name(page)).toHaveValue("deploy");
  await submit(page).click();
  await expect(beside(page)).toContainText("It was added, but its key cannot be shown");
  expect(await keysOf(page, hallkeep, "deploy")).toHaveLength(1);

  // The other one is lost on the way too.
  lose = 1;
  const another = beside(page).getByRole("button", { name: "Make a new key" });
  await another.click();
  await expect(beside(page)).toContainText("Hallkeep did not answer");
  expect(await working()).toBe(1);
  await another.click();
  await expect(beside(page)).toContainText("its key cannot be shown");
  expect(await keysOf(page, hallkeep, "deploy")).toHaveLength(2);
  await another.click();
  await expect(secret(page)).toBeVisible();
  expect(await working()).toBe(1);
  expect(await keysOf(page, hallkeep, "deploy")).toHaveLength(3);
});

test("ending an agent names what ends with it first", async ({ hallkeep, device: _, page }) => {
  const { home, people } = await northwind(hallkeep, page);
  await hallkeep.agentsWaitForNobody();
  const { key, id } = await agentWith(page, hallkeep, "deploy");
  const helper = await byAgent(hallkeep, key, "/keys", { agent: "helper-bot", role: "auditor" });
  expect(helper.status, await helper.text()).toBe(201);
  await hallkeep.database`UPDATE organizations SET agents_need_approval = true`;
  const waits = await byAgent(hallkeep, key, `/people/${people.get("Ana Duarte")}/roles`, {
    role: "admin",
  });
  expect(waits.status, await waits.text()).toBe(202);

  await page.goto(`${home}/agents?open=agent.${id}`);
  await beside(page).getByRole("button", { name: "End deploy" }).click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog.getByRole("listitem")).toHaveText([
    "The key that works now stops.",
    "The key of the agent helper-bot, which was made with one of these, stops too.",
    "The one request that it made and nobody has answered is dropped.",
  ]);
  await dialog.getByRole("button", { name: "Keep deploy" }).click();
  await expect(list(page).getByRole("listitem")).toHaveCount(2);
  // Ending one key leaves those that it made for others.
  await beside(page).getByText("Advanced").click();
  await beside(page).getByRole("button", { name: "End this key" }).click();
  await expect(dialog).toContainText("Keys that it made for other agents go on.");
  await dialog.getByRole("button", { name: "Keep the key" }).click();
  await beside(page).getByRole("button", { name: "End deploy" }).click();
  await dialog.getByRole("button", { name: "End it" }).click();

  await expect(beside(page)).toContainText("This agent ended on");
  await expect(beside(page).getByRole("button", { name: "End deploy" })).toHaveCount(0);
  await expect(list(page).getByRole("listitem")).toHaveCount(1);
  await expect(list(page)).toContainText("Does nothing now");
  await page.getByRole("checkbox", { name: "Show the ones that have ended" }).check();
  await expect(list(page).getByRole("listitem")).toHaveCount(2);
  await expect(list(page)).toContainText("ended on");

  await list(page).getByRole("button", { name: /helper-bot/ }).click();
  await expect(beside(page)).toContainText("It has no key that works: each has run out or was ended.");

  await beside(page).getByRole("button", { name: "End helper-bot" }).click();
  await expect(dialog.getByRole("listitem")).toHaveText([
    "No key of it works now. It ends all the same, and stays ended.",
  ]);
  await dialog.getByRole("button", { name: "Keep helper-bot" }).click();

  // The name is free again.
  await add(page).click();
  await name(page).fill("deploy");
  await submit(page).click();
  await expect(secret(page)).toBeVisible();
});

test("a key that does nothing says why, and a new one mends it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const { id } = await agentWith(page, hallkeep, "deploy");
  await ranOut(hallkeep, "deploy");
  await page.goto(`${home}/agents?open=agent.${id}`);
  await expect(list(page)).toContainText("Does nothing now");
  await expect(list(page)).toContainText("Its key has run out");
  await expect(beside(page)).toContainText("It can do nothing at the moment.");
  await expect(beside(page)).toContainText("each has run out or was ended. Make it a new one.");

  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  await beside(page).getByRole("button", { name: "Make the key" }).click();
  await kept(page).click();
  await expect(beside(page)).toContainText("Changes everything but who is an owner.");

  // Whoever made it has left since: it acts on nobody's word.
  await hallkeep.database`
    UPDATE memberships SET last_ended_at = clock_timestamp() WHERE name = 'Robin Vega'`;
  await page.reload();
  await expect(beside(page)).toContainText(
    "Robin Vega made its key and may not do this any more, or has left.",
  );
  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  await expect(beside(page)).toContainText(
    "The key it has now does nothing at the moment. It can work again when whoever made it may do this again, so end it if you do not want that.",
  );
  await expect(beside(page)).not.toContainText("goes on working");
});

test("who may only read sees agents and changes nothing, and an admin not an owner's", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home } = await northwind(hallkeep, page);
  const { id } = await agentWith(page, hallkeep, "deploy");
  const own = JSON.parse(hallkeep.run("key", "create", "ops", "--owner", "--json")) as {
    agent: { id: string };
  };
  await hallkeep.database`
    INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.organization_id, m.id, r.id FROM memberships m, roles r
    WHERE m.name = 'Ana Duarte' AND r.key = 'owner'`;
  const robinIs = (role: string) => hallkeep.database`
    UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE key = ${role})
    WHERE membership_id = (SELECT id FROM memberships WHERE name = 'Robin Vega')`;

  await robinIs("admin");
  await page.goto(`${home}/agents?open=agent.${own.agent.id}`);
  await expect(beside(page)).toContainText("Only an owner changes this agent.");
  await expect(beside(page).getByRole("button", { name: /new key|^End/i })).toHaveCount(0);
  await add(page).click();
  await expect(beside(page).getByRole("radio")).toHaveCount(2);

  await robinIs("auditor");
  await page.goto(`${home}/agents?open=agent.${id}`);
  await expect(beside(page)).toContainText("Only an admin changes this.");
  await expect(page.getByRole("button", { name: /Add an agent|new key|^End/i })).toHaveCount(0);
  await page.goto(`${home}/agents?open=new-agent`);
  await expect(beside(page).getByRole("textbox")).toHaveCount(0);
});

test("many agents are counted, looked for, and shown a page at a time", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  for (let at = 0; at < 55; at += 1) {
    await agentWith(page, hallkeep, `bot-${String(at).padStart(2, "0")}`, "auditor");
  }
  await page.goto(`${hallkeep.address}/console/northwind-dental/agents`);
  await expect(title(page)).toHaveText("55 agents");
  await expect(list(page).getByRole("listitem")).toHaveCount(50);
  await page.getByRole("button", { name: "Show more" }).click();
  await expect(list(page).getByRole("listitem")).toHaveCount(55);
  await page.getByRole("textbox", { name: "Find an agent" }).fill("bot-07");
  await expect(title(page)).toHaveText("1 agent found");
  await expect(list(page).getByRole("listitem")).toHaveCount(1);
  await page.getByRole("textbox", { name: "Find an agent" }).fill("nobody");
  await expect(page.getByText("No agent of that name")).toBeVisible();
});

test("adding an agent that changes things takes a sign-in from the last minutes, and keeps the form", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  await page.goto(`${hallkeep.address}/console/northwind-dental/agents?open=new-agent`);
  await name(page).fill("deploy");
  await beside(page).getByRole("radio", { name: /^Changes things/ }).check();
  await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '16 minutes'`;
  await submit(page).click();
  await beside(page).getByRole("button", { name: "Sign in again, and come back here" }).click();
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(name(page)).toHaveValue("deploy");
  await expect(beside(page).getByRole("radio", { name: /^Changes things/ })).toBeChecked();
  await submit(page).click();
  await expect(secret(page)).toBeVisible();
});

for (const [what, narrow] of [
  ["for one app", (app: string) => ({ apps: [app] })],
  ["that only reads", () => ({ read_only: true })],
] as const) {
  test(`a new key in place of one ${what} that ran out does no more`, async ({
    hallkeep,
    device: _,
    page,
  }) => {
    const { home, apps } = await northwind(hallkeep, page);
    const asked = { agent: "deploy", role: "admin", ...narrow(apps.get("grafana") ?? "") };
    const { agent } = await ask<{ agent: { id: string } }>(page, hallkeep, "POST", "/keys", asked);
    await ranOut(hallkeep, "deploy");
    await page.goto(`${home}/agents?open=new-key.${agent.id}`);
    await beside(page).getByRole("button", { name: "Make the key" }).click();
    await kept(page).click();
    const [old, made] = await keysOf(page, hallkeep, "deploy");
    expect([made?.apps, made?.read_only]).toEqual([old?.apps, old?.read_only]);
  });
}

test("a new key in place of one whose apps are gone only reads, and says why", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const asked = { agent: "deploy", role: "admin", apps: [apps.get("wiki")] };
  const { agent } = await ask<{ agent: { id: string } }>(page, hallkeep, "POST", "/keys", asked);
  await ask(page, hallkeep, "DELETE", `/apps/${apps.get("wiki")}`);
  await page.goto(`${home}/agents?open=agent.${agent.id}`);
  await expect(beside(page)).toContainText("The apps that it was to change are gone");
  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  await expect(beside(page)).toContainText("So this one only reads, unless you choose otherwise.");
  await expect(beside(page).getByRole("radio", { name: "Only reads" })).toBeChecked();
  await expect(beside(page).getByRole("radio", { name: /in every app/ })).not.toBeChecked();
  await beside(page).getByRole("button", { name: "Make the key" }).click();
  await kept(page).click();
  const made = (await keysOf(page, hallkeep, "deploy"))[1];
  expect([made?.apps, made?.read_only]).toEqual([[], true]);
});

test("two keys for two apps: the page names both", async ({ hallkeep, device: _, page }) => {
  const { home, apps } = await northwind(hallkeep, page);
  const add = (app: string) =>
    ask<{ agent: { id: string } }>(page, hallkeep, "POST", "/keys", {
      agent: "deploy",
      role: "admin",
      apps: [apps.get(app)],
    });
  const { agent } = await add("grafana");
  await add("wiki");
  await page.goto(`${home}/agents?open=agent.${agent.id}`);
  const named = beside(page).locator(".app-list").first().getByRole("listitem");
  await expect(named).toHaveCount(2);
  await expect(beside(page)).toContainText("Wiki");
  await expect(beside(page)).toContainText("Grafana");

  // And one with no limit beside them changes everything.
  await ask(page, hallkeep, "POST", "/keys", { agent: "deploy" });
  await page.reload();
  await expect(beside(page)).toContainText("Changes everything but who is an owner.");
  await expect(beside(page)).not.toContainText("It changes only these apps");
});

test("an app's title stands apart from what Hallkeep says of it", async ({
  hallkeep,
  device: _,
  page,
}) => {
  const { home, apps } = await northwind(hallkeep, page);
  const odd = "none. It only reads, and nothing more.";
  await hallkeep.database`UPDATE apps SET title = ${odd} WHERE name = 'grafana'`;
  const asked = { agent: "deploy", role: "admin", apps: [apps.get("grafana")] };
  const { agent } = await ask<{ agent: { id: string } }>(page, hallkeep, "POST", "/keys", asked);
  await page.goto(`${home}/agents?open=agent.${agent.id}`);
  const sentence = beside(page).getByText("It changes only these apps:");
  await expect(sentence).toHaveText("It changes only these apps:");
  await expect(beside(page).locator(".app-list").first().getByRole("button")).toContainText(odd);
  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  await expect(beside(page).getByText("which was for these apps alone:")).not.toContainText(odd);
  await expect(beside(page).locator(".app-list").getByRole("button")).toContainText(odd);
});

test("when the next key takes a sign-in first, the page says that the lost one is ended", async ({
  hallkeep,
  device: _,
  page,
}) => {
  await setUp(hallkeep, page);
  let lose = 1;
  await page.route("**/api/v1/organizations/*/keys", async (route) => {
    if (route.request().method() !== "POST" || lose === 0) return route.continue();
    lose -= 1;
    await route.fetch();
    await route.abort();
  });
  await page.goto(`${hallkeep.address}/console/northwind-dental/agents?open=new-agent`);
  await name(page).fill("deploy");
  await beside(page).getByRole("radio", { name: /^Changes things/ }).check();
  await submit(page).click();
  await expect(beside(page)).toContainText("Try again just as it is.");
  await submit(page).click();
  await expect(beside(page)).toContainText("its key cannot be shown");
  await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '16 minutes'`;
  await beside(page).getByRole("button", { name: "Make a new key" }).click();
  const said = beside(page).getByRole("alert");
  await expect(said).toContainText("The lost key is ended, and the new one is not made yet");
  await expect(said).not.toContainText("Nothing was changed");
  await expect(said.getByRole("button", { name: "Sign in again, and come back here" })).toBeVisible();
  expect((await keysOf(page, hallkeep, "deploy")).map((key) => key.state)).toEqual(["ended"]);
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`the pages of agents, at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
    }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      const { home, apps } = await northwind(hallkeep, page);
      const long = `patient-reminder-agent-that-runs-at-night-${"x".repeat(21)}`;
      const { key, id } = await agentWith(page, hallkeep, "deploy");
      await agentWith(page, hallkeep, long, "auditor");
      await agentWith(page, hallkeep, "old-script", "auditor");
      await ranOut(hallkeep, "old-script");
      await ask(page, hallkeep, "POST", "/keys", {
        agent: "deploy",
        apps: [apps.get("grafana")],
        expires_in_days: 7,
      });
      await hallkeep.agentsWaitForNobody();
      await byAgent(hallkeep, key, "/groups", {
        name: "night",
        title: `<i>Night</i> shift ${"Averylongword".repeat(8)}`,
      });
      const narrowed = await ask<{ agent: { id: string } }>(page, hallkeep, "POST", "/keys", {
        agent: "grafana-keeper",
        role: "admin",
        apps: [apps.get("grafana"), apps.get("wiki")],
        expires_in_days: 7,
      });
      await hallkeep.database`
        UPDATE apps SET title = ${"Averylongapptitle".repeat(8)} WHERE name = 'wiki'`;
      const shot = async (of: string, path: string, act?: () => Promise<unknown>) => {
        await page.goto(home + path, { waitUntil: "networkidle" });
        await act?.();
        await held(page, of, `${width}-${colorScheme}`, true);
      };
      await shot("agents", "/agents");
      await shot("agent", `/agents?open=agent.${id}`);
      await shot("agent-narrowed", `/agents?open=agent.${narrowed.agent.id}`, async () => {
        await beside(page).getByText("Advanced").click();
      });
      await shot("agent-new-key", `/agents?open=new-key.${narrowed.agent.id}`, async () => {
        await beside(page)
          .getByRole("checkbox", { name: /^End the old key/ })
          .check();
      });
      // With another like the first, the old one is what the page says first.
      await ask(page, hallkeep, "POST", "/keys", { agent: "deploy", role: "admin" });
      await shot("agent-old-key", `/agents?open=agent.${id}`);
      await shot("agent-old-key-end", `/agents?open=agent.${id}`, async () => {
        await beside(page).getByRole("button", { name: "End the old key" }).click();
        await expect(page.getByRole("alertdialog")).toBeVisible();
      });
      await shot("agent-end", `/agents?open=agent.${id}`, async () => {
        await beside(page).getByRole("button", { name: "End deploy" }).click();
        await expect(page.getByRole("alertdialog")).toBeVisible();
      });
      await shot("agent-add", "/agents?open=new-agent", async () => {
        await name(page).fill("Front desk helper");
        await beside(page).getByRole("radio", { name: /^Changes things/ }).check();
        await beside(page).getByText("Advanced").click();
      });
      await shot("agent-key", "/agents?open=new-agent", async () => {
        await name(page).fill("Front desk helper");
        await submit(page).click();
        await expect(secret(page)).toBeVisible();
      });
    });
  }
}
