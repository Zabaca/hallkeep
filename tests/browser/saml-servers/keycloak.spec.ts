// Keycloak as a company's own login server. What an admin has to set there is in docs/saml-login, and stands here
// as it is done, by the API that its own console uses.

import { expect, test } from "../hallkeep.ts";
import { press } from "../journeys/around.ts";
import { added, asks, beside, comesInByIt, given, keeps, says, setsOff } from "./common.ts";

const HOST = "keycloak.northwind.example";
const REALM = `https://${HOST}/realms/northwind`;

/** What its admin's console asks for. A piece of XML goes as it is. */
async function admin(method: string, path: string, sent?: object | string) {
  const form = { client_id: "admin-cli", grant_type: "password", username: "admin", password: "only-for-this-test" };
  const token = await asks(
    "POST",
    `https://${HOST}/realms/master/protocol/openid-connect/token`,
    { "content-type": "application/x-www-form-urlencoded" },
    new URLSearchParams(form).toString(),
  );
  const said = await asks(
    method,
    `https://${HOST}/admin/realms/northwind${path}`,
    {
      authorization: `Bearer ${JSON.parse(token).access_token}`,
      "content-type": typeof sent === "string" ? "application/xml" : "application/json",
    },
    typeof sent === "string" ? sent : JSON.stringify(sent),
  );
  return said === "" ? undefined : JSON.parse(said);
}

test("somebody signs in from Keycloak, by what it is told of Hallkeep", async ({
  browser,
  complaints,
}) => {
  await beside(HOST, browser, complaints, async (around) => {
    const owner = await around.owner();
    keeps(owner, "keycloak");
    const { login, ours } = await added(around);
    const theirs = () => asks("GET", `${REALM}/protocol/saml/descriptor`);
    await given(around, login, await theirs());

    // Made from Hallkeep's metadata, it asks for a signed request, whatever that says.
    await admin("POST", "/clients", await admin("POST", "/client-description-converter", ours));
    const [made] = await admin("GET", `/clients?clientId=${encodeURIComponent(login.saml.our_id)}`);
    const sets = (attributes: Record<string, string>) => {
      Object.assign(made.attributes, attributes);
      return admin("PUT", `/clients/${made.id}`, made);
    };
    await setsOff(owner, login);
    await expect(owner.getByText("Invalid requester")).toBeVisible();
    await sets({ "saml.client.signature": "false" });

    await setsOff(owner, login);
    await owner.getByLabel("Username or email").fill("robin");
    await owner.getByRole("textbox", { name: "Password" }).fill("password-of-robin");
    await press(owner, "Sign In");
    await says(owner, /Its own id for them\s*G-/);
    await says(owner, "Hallkeep knows somebody again by that id alone.");

    // A name and an address come once it is told to send them, and Hallkeep under which names.
    for (const [name, property] of [["mail", "email"], ["name", "firstName"]]) {
      await admin("POST", `/clients/${made.id}/protocol-mappers/models`, {
        name,
        protocol: "saml",
        protocolMapper: "saml-user-property-mapper",
        config: { "user.attribute": property, "attribute.name": name, "attribute.nameformat": "Basic" },
      });
    }
    const saml = { address_attribute: "mail", name_attribute: "name" };
    await around.api("PATCH", `/${login.id}`, { saml });
    await setsOff(owner, login);
    await says(owner, "robin@example.com");

    // A new key stands in its metadata at once, and signs once it comes first.
    const { id: parentId } = await admin("GET", "");
    const next = (priority: string) => ({
      name: "next",
      providerId: "rsa-generated",
      providerType: "org.keycloak.keys.KeyProvider",
      parentId,
      config: { priority: [priority], enabled: ["true"], active: ["true"], keySize: ["2048"] },
    });
    await admin("POST", "/components", next("50"));
    await setsOff(owner, login);
    await says(owner, "Northwind works");
    const [{ id }] = await admin("GET", "/components?name=next");
    await admin("PUT", `/components/${id}`, { ...next("200"), id });
    await setsOff(owner, login);
    await says(owner, "The answer is not signed as Hallkeep needs it");
    expect((await given(around, login, await theirs())).certificates).toHaveLength(2);
    await setsOff(owner, login);
    await says(owner, "Northwind works");

    // By their address: Google does so as it comes, and whoever sets a server up by hand often does.
    await sets({ saml_name_id_format: "email" });
    await setsOff(owner, login);
    await says(owner, "Your server tells people apart by their email address.");

    // Encrypted, for a key that it makes for this app itself.
    const { certificate } = await admin("POST", `/clients/${made.id}/certificates/saml.encryption/generate`);
    await sets({ "saml.encrypt": "true", "saml.encryption.certificate": certificate });
    await setsOff(owner, login);
    await says(owner, "The answer is encrypted, which Hallkeep does not read.");

    await sets({ "saml.encrypt": "false", saml_name_id_format: "persistent" });
    await comesInByIt(around, owner, login);
  });
});
