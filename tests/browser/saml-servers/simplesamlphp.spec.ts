// SimpleSAMLphp as a company's own login server. Its settings are in tests/saml/servers/simplesamlphp, and what an
// admin adds to them for Hallkeep (docs/saml-login) goes into a folder that the container reads.

import { writeFileSync } from "node:fs";
import { test } from "../hallkeep.ts";
import { press } from "../journeys/around.ts";
import { added, asks, beside, comesInByIt, given, keeps, says, setsOff } from "./common.ts";

const HOST = "simplesamlphp.northwind.example";
const PERSISTENT = "urn:oasis:names:tc:SAML:2.0:nameid-format:persistent";

const write = (name: string, text: string) =>
  writeFileSync(`${process.env.SERVER_FILES}/${name}`, text);

test("somebody signs in from SimpleSAMLphp, once it gives them a name that stays", async ({
  browser,
  complaints,
}) => {
  await beside(HOST, browser, complaints, async (around) => {
    const owner = await around.owner();
    keeps(owner, "simplesamlphp");
    const { login, ours } = await added(around);
    write("hallkeep.xml", ours);
    write("more.json", "{}");
    const theirs = await asks("GET", `https://${HOST}/simplesaml/module.php/saml/idp/metadata`);
    await given(around, login, theirs);
    await around.api("PATCH", `/${login.id}`, {
      saml: { address_attribute: "mail", name_attribute: "displayName" },
    });

    // As it comes, it has another name for everybody at each sign-in, though Hallkeep's metadata asks for one that stays.
    await setsOff(owner, login);
    await owner.getByLabel("Username").fill("robin");
    await owner.getByLabel("Password").fill("password-of-robin");
    await press(owner, "Login");
    await says(owner, "choose a NameID that stays the same: persistent instead of transient");

    const filter = { class: "saml:PersistentNameID", identifyingAttribute: "uid" };
    write("more.json", JSON.stringify({ authproc: { 1: filter }, NameIDFormat: PERSISTENT }));
    await setsOff(owner, login);
    await says(owner, "Northwind works");
    await says(owner, "Robin Vega");
    await says(owner, "robin@northwind.example");
    await comesInByIt(around, owner, login);
  });
});
