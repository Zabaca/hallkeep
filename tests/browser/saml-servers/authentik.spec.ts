// authentik as a company's own login server, set up over the API that its own pages use, as docs/saml-login says.

import { expect, test } from "../hallkeep.ts";
import { CONSOLE, follow } from "../journeys/around.ts";
import { added, asks, beside, comesInByIt, given, keeps, leaves, says, setsOff } from "./common.ts";

const HOST = "authentik.northwind.example";

type Json = Record<string, any>;

async function admin(method: string, path: string, sent?: Json | FormData): Promise<Json> {
  const body = new Response(sent instanceof FormData ? sent : JSON.stringify(sent));
  const kind = sent instanceof FormData ? body.headers.get("content-type") : "application/json";
  const headers = { authorization: "Bearer only-for-this-test", "content-type": `${kind}` };
  const said = await asks(method, `https://${HOST}/api/v3${path}`, headers, await body.text());
  return said === "" ? {} : JSON.parse(said);
}

test("somebody signs in from authentik, and its tile leads to a page that says how", async ({
  browser,
  complaints,
}) => {
  await beside(HOST, browser, complaints, async (around) => {
    const owner = await around.owner();
    keeps(owner, "authentik");
    const { login, ours } = await added(around);

    // "SAML Provider from Metadata", then an application for it.
    const { results: flows } = await admin("GET", "/flows/instances/?page_size=100");
    const flow = (slug: string) => flows.find((one: Json) => one.slug === slug).pk;
    const form = new FormData();
    form.set("name", "Hallkeep");
    form.set("authorization_flow", flow("default-provider-authorization-implicit-consent"));
    form.set("invalidation_flow", flow("default-provider-invalidation-flow"));
    form.set("file", new Blob([ours], { type: "application/xml" }), "hallkeep.xml");
    await admin("POST", "/providers/saml/import_metadata/", form);
    const { results } = await admin("GET", "/providers/saml/?search=Hallkeep");
    const provider = `/providers/saml/${results[0].pk}/`;
    await admin("POST", "/core/applications/", { name: "Hallkeep", slug: "hallkeep", provider: results[0].pk });
    const robin = { username: "robin", name: "Robin Vega", email: "robin@northwind.example" };
    const { pk } = await admin("POST", "/core/users/", robin);
    await admin("POST", `/core/users/${pk}/set_password/`, { password: "password-of-robin" });

    await given(around, login, (await admin("GET", `${provider}metadata/`)).metadata);
    const claims = "http://schemas.xmlsoap.org/ws/2005/05/identity/claims";
    await around.api("PATCH", `/${login.id}`, {
      saml: { address_attribute: `${claims}/emailaddress`, name_attribute: `${claims}/name` },
    });

    await setsOff(owner, login);
    await owner.getByLabel("Email or Username").fill("robin");
    await owner.keyboard.press("Enter");
    // The first step has a field for a password too, which nobody sees.
    await owner.getByRole("link", { name: "Not you?" }).waitFor();
    await owner.locator("input[name=password]").fill("password-of-robin");
    await owner.keyboard.press("Enter");
    await says(owner, "Northwind works");
    await says(owner, "Robin Vega");
    await says(owner, "Hallkeep knows somebody again by that id alone.");

    for (const [sign_assertion, sign_response] of [[false, true], [true, true]]) {
      await admin("PATCH", provider, { sign_assertion, sign_response });
      await setsOff(owner, login);
      await says(owner, "Northwind works");
    }
    await comesInByIt(around, owner, login);

    // From its own page of apps comes an answer that nobody here asked for. One more step, and they are in.
    await leaves(owner);
    await owner.goto(`https://${HOST}/if/user/`);
    const opened = owner.context().waitForEvent("page", { timeout: 5_000 }).catch(() => owner);
    await owner.getByRole("link", { name: "Hallkeep" }).first().click();
    const tile = await opened;
    await expect(tile.getByRole("heading", { level: 1 })).toHaveText("One more step");
    await follow(tile, "Go on with Northwind");
    await expect(tile).toHaveURL(CONSOLE);
  });
});
