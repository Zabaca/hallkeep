// What a page is told, and what the parts for React write. A tab that somebody comes back to is tried in a
// browser: tests/browser/library/notes.spec.ts.

import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { HallkeepProvider, SignIn, SignOut, SwitchOrganization, useSession } from "../src/react.tsx";
import { HARBOR, LAKESIDE, setUp } from "./fake.ts";

async function signedIn(more: Parameters<typeof setUp>[0] = {}) {
  const one = setUp(more);
  await one.signIn(undefined, LAKESIDE.id);
  const me = async (method = "GET") => (await one.app.handle(one.browser.request("/auth/me", { method })))!;
  return { ...one, me };
}

describe("a page is told", () => {
  test("who is there and where, and nothing that opens anything", async () => {
    const { app, session, me } = await signedIn();
    const now = (await session())!;
    const answer = await me();
    const said = await answer.json();
    expect(said).toEqual({
      visitor: { person: now.person, organization: LAKESIDE, roles: ["editor"] },
      named: ["editor", "reader"],
      base: "/auth",
    });
    expect(said).toEqual(JSON.parse(JSON.stringify(app.forBrowser(now))));
    // What is put into a session by hand does not go along either.
    expect(JSON.stringify(app.forBrowser({ ...now, accessToken: now.accessToken }))).not.toContain(now.accessToken);
    expect(answer.headers.get("cache-control")).toBe("no-store");
    expect(answer.headers.get("x-content-type-options")).toBe("nosniff");
    expect((await me("POST")).status).toBe(405);
  });

  test("that nobody is, and not that when Hallkeep does not answer", async () => {
    const one = await signedIn();
    one.fake.holds = 1;
    await one.app.refresh(one.browser.request("/"));
    one.fake.down = 503;
    const answer = await one.me();
    expect([answer.status, (await answer.json()).error]).toEqual([503, "unavailable"]);
    one.fake.down = 0;
    one.fake.end();
    expect((await (await one.me()).json()).visitor).toBeNull();
  });
});

describe("the parts for React", () => {
  const { app } = setUp({ path: "/in" });
  const nobody = app.forBrowser(null);
  const robin = { ...nobody, visitor: { person: { sub: "person-1", name: "Robin Vega" }, organization: HARBOR, roles: ["reader" as const] } };

  test("say who is there, with the roles that the app named", () => {
    function Who({ asks }: { asks: string }) {
      const session = useSession();
      return session ? `${session.person.name} at ${session.organization.name}: ${session.hasRole(asks)}` : "nobody";
    }
    const who = (from: typeof nobody, asks: string) =>
      renderToStaticMarkup(
        <HallkeepProvider from={from}>
          <Who asks={asks} />
        </HallkeepProvider>,
      );
    expect(who(robin, "reader")).toBe("<div>Robin Vega at harbor-books: true</div>");
    expect(who(robin, "editor")).toBe("<div>Robin Vega at harbor-books: false</div>");
    expect(who(nobody, "editor")).toBe("<div>nobody</div>");
    expect(() => who(robin, "admin")).toThrow("does not name it");
    expect(() => renderToStaticMarkup(<Who asks="editor" />)).toThrow("no HallkeepProvider");
  });

  test("lead to the routes of the library", () => {
    const written = renderToStaticMarkup(
      <HallkeepProvider from={nobody}>
        <SignIn returnTo="/notes?a=1&b=2" organization={HARBOR.id} className="go" />
        <SwitchOrganization returnTo="/notes" organization={HARBOR.id}>
          Harbor
        </SwitchOrganization>
        <SignOut />
      </HallkeepProvider>,
    );
    expect(written).toBe(
      `<div><a class="go" href="/in/sign-in?return_to=%2Fnotes%3Fa%3D1%26b%3D2&amp;organization=${HARBOR.id}">Sign in</a>` +
        `<form action="/in/switch" method="post"><input type="hidden" name="organization" value="${HARBOR.id}"/><input type="hidden" name="return_to" value="/notes"/><button>Harbor</button></form>` +
        `<form action="/in/sign-out" method="post"><button>Sign out</button></form></div>`,
    );
  });

  test("bring nothing of the server into a page", async () => {
    const made = await Bun.build({ entrypoints: [`${import.meta.dir}/../src/react.tsx`], target: "browser", external: ["react"] });
    const text = await made.outputs[0]!.text();
    expect(text).toContain("/sign-out");
    expect(text).not.toMatch(/openid|jose|clientSecret/);
  });
});
