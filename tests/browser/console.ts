// The console with something in it, for its tests.

import { expect, type Page } from "@playwright/test";
import { type Hallkeep, setUp } from "./hallkeep.ts";

/** Asks the API as the person who is signed in in this browser. */
export async function ask<T = { id: string }>(
  page: Page,
  hallkeep: Hallkeep,
  method: "GET" | "POST" | "PATCH" | "DELETE",
  path: string,
  data?: object,
): Promise<T> {
  const answer = await page.request.fetch(
    `${hallkeep.address}/api/v1/organizations/northwind-dental${path}`,
    { method, headers: { origin: hallkeep.address }, ...(data === undefined ? {} : { data }) },
  );
  expect(answer.ok(), `${method} ${path}: ${await answer.text()}`).toBe(true);
  return (answer.status() === 204 ? undefined : await answer.json()) as T;
}

/** Makes people members, as somebody who was invited would be, and gives the ids of their places. */
export async function addPeople(
  hallkeep: Hallkeep,
  people: { name: string; address: string }[],
): Promise<Map<string, string>> {
  const rows = people.map((one) => ({ ...one, person: crypto.randomUUID(), id: crypto.randomUUID() }));
  const db = hallkeep.database;
  await db`INSERT INTO people (id, name)
    SELECT * FROM unnest(${rows.map((one) => one.person)}::uuid[], ${rows.map((one) => one.name)}::text[])`;
  await db`INSERT INTO memberships (id, organization_id, person_id, name, address)
    SELECT one.id, o.id, one.person, one.name, one.address FROM organizations o, unnest(
      ${rows.map((one) => one.id)}::uuid[], ${rows.map((one) => one.person)}::uuid[],
      ${rows.map((one) => one.name)}::text[], ${rows.map((one) => one.address)}::text[]
    ) AS one (id, person, name, address)`;
  return new Map(rows.map((one) => [one.name, one.id]));
}

const NAMES = ["Ana Duarte", "Jonas Weber", "Mina Okafor", "Priya Natarajan", "Sam Whitlock", "Tomas Lind"];

/** A small practice: six people beside the owner, three groups and four apps. */
export async function northwind(hallkeep: Hallkeep, page: Page) {
  await setUp(hallkeep, page);
  const people = await addPeople(
    hallkeep,
    NAMES.map((name) => ({
      name,
      address: `${name.toLowerCase().replace(" ", ".")}@example.com`,
    })),
  );
  const groups = new Map<string, string>();
  for (const [title, name] of [
    ["Everyone at the practice", "everyone"],
    ["Front desk", "front-desk"],
    ["Bookkeeping", "bookkeeping"],
  ] as const) {
    const { id } = await ask(page, hallkeep, "POST", "/groups", { name, title });
    groups.set(name, id);
  }
  const put = (group: string, person: string) =>
    ask(page, hallkeep, "POST", `/groups/${groups.get(group)}/members`, { person: people.get(person) });
  for (const name of NAMES) await put("everyone", name);
  for (const name of ["Ana Duarte", "Jonas Weber", "Sam Whitlock"]) await put("front-desk", name);
  await put("bookkeeping", "Priya Natarajan");
  const apps = new Map<string, string>();
  for (const [title, name] of [
    ["Grafana", "grafana"],
    ["Nextcloud", "nextcloud"],
    ["Patient recall", "patient-recall"],
    ["Wiki", "wiki"],
  ] as const) {
    const made = await ask<{ id?: string; app?: { id: string } }>(page, hallkeep, "POST", "/apps", {
      name,
      title,
      oidc: { redirect_addresses: [`https://${name}.example.com/callback`] },
    });
    apps.set(name, made.app?.id ?? made.id ?? "");
  }
  const give = (app: string, group: string) =>
    ask(page, hallkeep, "POST", "/access", { app: apps.get(app), group: groups.get(group) });
  await give("nextcloud", "everyone");
  await give("wiki", "everyone");
  await give("patient-recall", "front-desk");
  await ask(page, hallkeep, "POST", "/access", {
    app: apps.get("grafana"),
    person: people.get("Mina Okafor"),
  });
  return { people, groups, apps, home: `${hallkeep.address}/console/northwind-dental` };
}
