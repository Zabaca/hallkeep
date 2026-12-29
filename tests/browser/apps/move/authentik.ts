// The authentik from which an app is moved, filled over its own API, and somebody who signs in there.

import { createHmac } from "node:crypto";
import { type BrowserContext, expect, type Page } from "@playwright/test";
import { compose, inside } from "../common.ts";

export const authentik = "https://auth.example.com";
export const token = "only-for-a-run-that-is-thrown-away";
const api = `http://127.0.0.1:${process.env.AUTHENTIK_PORT}/api/v3/`;

type Json = Record<string, any>;

async function ask(method: string, path: string, body?: Json): Promise<Json> {
  const answer = await fetch(`${api}${path}`, {
    method,
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: body && JSON.stringify(body),
  });
  const said = await answer.text();
  if (!answer.ok) throw new Error(`authentik: ${method} ${path}: ${answer.status} ${said}`);
  return said === "" ? {} : JSON.parse(said);
}

/** A person who signs in there with a password and the digits of an app, and here with the same. */
export interface Somebody {
  login: string;
  name: string;
  email: string;
  password: string;
  /** The key of the app with digits, in hexadecimal as authentik has it. */
  digits: string;
  context: BrowserContext;
  page: Page;
}

/** The digits of now. Each counts once, so whoever needs some again waits for the next. */
const used = new Set<string>();
export async function digitsOf(who: Somebody): Promise<string> {
  for (;;) {
    const step = Math.floor(Date.now() / 30_000);
    if (!used.has(`${who.login} ${step}`)) {
      used.add(`${who.login} ${step}`);
      const counter = Buffer.alloc(8);
      counter.writeBigUInt64BE(BigInt(step));
      const made = createHmac("sha1", Buffer.from(who.digits, "hex")).update(counter).digest();
      const at = made[19]! & 15;
      return String((made.readUInt32BE(at) & 0x7fffffff) % 1_000_000).padStart(6, "0");
    }
    await new Promise((resolve) => setTimeout(resolve, 1_000));
  }
}

/** Starts it, which takes some minutes, and waits until what it makes for itself is there. */
export async function starts() {
  compose("up", "--detach", "--quiet-pull", "authentik", "authentik-worker", "proxy");
  const isThere = async () => {
    const flows = await ask("GET", "flows/instances/?page_size=100").catch(() => ({ results: [] }));
    const scopes = await ask("GET", "propertymappings/provider/scope/?page_size=100").catch(() => ({ results: [] }));
    const keys = await ask("GET", "crypto/certificatekeypairs/?has_key=true").catch(() => ({ results: [] }));
    const names = flows.results.map((one: Json) => one.slug);
    return (
      names.includes("default-authentication-flow") &&
      names.includes("default-provider-invalidation-flow") &&
      names.includes("default-provider-authorization-implicit-consent") &&
      scopes.results.some((one: Json) => one.scope_name === "offline_access") &&
      keys.results.length > 0
    );
  };
  await expect.poll(isThere, { timeout: 8 * 60_000, intervals: [3_000] }).toBe(true);
}

/** Everybody is of the staff, and the first of them in the group that leads, if there is one. */
export async function addPeople(people: Somebody[], leads?: string) {
  const group = await ask("POST", "core/groups/", { name: "staff" });
  const more = leads && (await ask("POST", "core/groups/", { name: leads }));
  for (const one of people) {
    const { pk } = await ask("POST", "core/users/", {
      username: one.login,
      name: one.name,
      email: one.email,
      groups: more && one === people[0] ? [group.pk, more.pk] : [group.pk],
      type: "internal",
    });
    await ask("POST", `core/users/${pk}/set_password/`, { password: one.password });
  }
  const code = [
    "from authentik.core.models import User",
    "from authentik.stages.authenticator_totp.models import TOTPDevice",
    ...people.map(
      (one) =>
        `TOTPDevice.objects.create(user=User.objects.get(username='${one.login}'), name='phone', confirmed=True, key='${one.digits}')`,
    ),
    "print('GIVEN')",
  ];
  expect(inside("authentik-worker", "ak", "shell", "-c", code.join("\n"))).toContain("GIVEN");
}

/** Adds an app there that everybody of the staff can open, and gives its client id and secret. */
export async function addApp(slug: string, known: { by: string; back: string; verified: boolean; isPublic: boolean }) {
  const { results: flows } = await ask("GET", "flows/instances/?page_size=100");
  const flow = (slug: string) => flows.find((one: Json) => one.slug === slug).pk;
  const { results: scopes } = await ask("GET", "propertymappings/provider/scope/?page_size=100");
  const wanted = ["openid", "profile", "email", "offline_access"].map((name) =>
    scopes.find((one: Json) => one.scope_name === name && one.managed),
  );
  if (known.verified) {
    // authentik says of no address that it was shown to be somebody's, and some apps take only such.
    wanted[2] = await ask("POST", "propertymappings/provider/scope/", {
      name: "Address, as shown to be theirs",
      scope_name: "email",
      expression: 'return {"email": request.user.email, "email_verified": True}',
    });
  }
  const { results: keys } = await ask("GET", "crypto/certificatekeypairs/?has_key=true");
  const provider = await ask("POST", "providers/oauth2/", {
    name: slug,
    authorization_flow: flow("default-provider-authorization-implicit-consent"),
    invalidation_flow: flow("default-provider-invalidation-flow"),
    sub_mode: known.by,
    client_type: known.isPublic ? "public" : "confidential",
    grant_types: ["authorization_code", "refresh_token"],
    redirect_uris: [{ matching_mode: "strict", url: known.back }],
    property_mappings: wanted.map((one) => one!.pk),
    signing_key: keys[0].pk,
  });
  const app = await ask("POST", "core/applications/", { name: slug, slug, provider: provider.pk });
  const { results: groups } = await ask("GET", "core/groups/?name=staff");
  await ask("POST", "policies/bindings/", { target: app.pk, group: groups[0].pk, order: 0 });
  return { client_id: provider.client_id as string, client_secret: provider.client_secret as string };
}

/** The id of each person that it tells an app when nobody chose otherwise, as its API has it. */
export async function idsOfAll(): Promise<string[]> {
  const { results } = await ask("GET", "core/users/?page_size=100");
  return results.map((one: Json) => one.uid);
}

/** At authentik's sign-in page: the sign-in name, the password and the digits. */
export async function signsInThere(who: Somebody) {
  const { page } = who;
  await expect(page).toHaveURL(new RegExp(`^${authentik}/if/flow/`));
  await answer(page, "uidField", who.login);
  await answer(page, "password", who.password);
  await page.locator('input[name="code"]').waitFor();
  await answer(page, "code", await digitsOf(who));
}

/** Its page draws itself anew at each step, and what is sent while it does so is lost. */
async function answer(page: Page, name: string, value: string) {
  const field = page.locator(`input[name="${name}"]:visible`);
  await field.waitFor();
  await expect(async () => {
    if ((await field.count()) === 0) return;
    await field.fill(value, { timeout: 2_000 });
    await page.getByRole("button", { name: /^(Log in|Continue)$/ }).click({ timeout: 2_000 });
    await field.waitFor({ state: "detached", timeout: 5_000 });
  }).toPass({ timeout: 60_000 });
}
