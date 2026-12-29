// What the page for agents (docs/apps/agents.md) has them write is tried here as it stands there.

import { expect, test } from "bun:test";
import { HallkeepError } from "../src/index.ts";
import { HARBOR, LAKESIDE, setUp } from "./fake.ts";

test("the stand-in for an app's own tests does what the library does", async () => {
  const page = await Bun.file(`${import.meta.dir}/../../../docs/apps/agents.md`).text();
  const [code] = [...page.matchAll(/```ts\n(.*?)```/gs)].map((found) => found[1]!).filter((one) => one.startsWith("function signedIn"));
  const plain = new Bun.Transpiler({ loader: "ts" }).transformSync(code!.replace(/^function/, "export function")).replace(/^export /m, "");
  const { app, browser, signIn } = setUp();
  const signedIn = new Function("hallkeep", "HallkeepError", `${plain}\nreturn signedIn;`)(app, HallkeepError) as (id: string, roles: string[]) => typeof app;

  await signIn(undefined, LAKESIDE.id);
  const request = browser.request("/");
  for (const one of [app, signedIn(LAKESIDE.id, ["editor"])]) {
    for (const ask of [one.session, one.refresh]) {
      const session = (await ask(request, { organization: LAKESIDE.id }))!;
      expect([session.organization.id, session.hasRole("editor"), session.hasRole("reader")]).toEqual([LAKESIDE.id, true, false]);
      await expect(ask(request, { organization: HARBOR.id })).rejects.toMatchObject({ code: "organization", organization: HARBOR.id });
    }
    expect(one.signInPath("/")).toBe("/auth/sign-in?return_to=%2F");
  }
});
