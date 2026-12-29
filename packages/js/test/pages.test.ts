// What the page for agents (docs/apps/agents.md) has them write is tried here as it stands there.

import { expect, test } from "bun:test";
import { randomBytes } from "node:crypto";
import { createHallkeep, HallkeepError, type Hallkeep, memoryStore } from "../src/index.ts";
import { HARBOR, LAKESIDE, setUp } from "./fake.ts";

type App = Hallkeep<string>;

/** A part of the page in code, by a line in it. */
async function part(line: string): Promise<string> {
  const page = await Bun.file(`${import.meta.dir}/../../../docs/apps/agents.md`).text();
  const found = [...page.matchAll(/```ts\n(.*?)```/gs)].map((one) => one[1]!.replace(/^ {3}/gm, "")).find((one) => one.includes(line));
  if (!found) throw new Error(`The page has no part with ${line}`);
  return new Bun.Transpiler({ loader: "ts" }).transformSync(found.replace(/^export /gm, ""));
}

test("the stand-in for an app's own tests does what the library does", async () => {
  const made = `${await part("makeHallkeep")}\n${await part("signedIn")}\nreturn { hallkeep, signedIn };`;
  const names = { createHallkeep, memoryStore, HallkeepError, randomBytes };
  type Made = { hallkeep: App; signedIn: (id: string, roles: string[], now?: string[]) => App };
  const page = new Function(...Object.keys(names), made)(...Object.values(names)) as Made;

  const { app, browser, signIn } = setUp();
  await signIn(undefined, LAKESIDE.id);
  const request = browser.request("/");
  for (const one of [app, page.signedIn(LAKESIDE.id, ["editor"])] as App[]) {
    for (const ask of [one.session, one.refresh]) {
      const session = (await ask(request, { organization: LAKESIDE.id }))!;
      expect([session.organization.id, session.hasRole("editor")]).toEqual([LAKESIDE.id, true]);
      expect((await ask(request))?.organization.id).toBe(LAKESIDE.id);
      await expect(ask(request, { organization: HARBOR.id })).rejects.toMatchObject({ code: "organization", organization: HARBOR.id });
    }
    expect(one.signInPath("/")).toBe("/auth/sign-in?return_to=%2F");
  }
  // A role that is gone by now is there for `session` and not for `refresh`.
  const late = page.signedIn(LAKESIDE.id, ["editor"], []);
  expect([(await late.session(request))?.hasRole("editor"), (await late.refresh(request))?.hasRole("editor")]).toEqual([true, false]);
  // And the app as it is made there has nobody signed in, without a Hallkeep.
  expect(await page.hallkeep.session(new Request("http://localhost:3000/"))).toBeNull();
});

test("the README asks again as the example does", async () => {
  const [readme, back] = await Promise.all(["packages/js/README.md", "examples/app/back.js"].map((one) => Bun.file(`${import.meta.dir}/../../../${one}`).text()));
  expect(readme).toContain(back!.replace(/^(\/\/.*\n)+/, ""));
});
