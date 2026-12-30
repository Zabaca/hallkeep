// Ticket 45, part i: a company's own server by SAML is set up in the console. Our values are copied, theirs are read
// from their metadata before anything is saved, and certificates come and go. Trying it is in journeys/, and nobody
// turns one on yet.

import type { Page } from "@playwright/test";
import { beside, held, northwind } from "./console.ts";
import { expect, test } from "./hallkeep.ts";
import { pair } from "./journeys/around.ts";

async function shown(page: Page, name: string) {
  const was = page.viewportSize() ?? { width: 1280, height: 800 };
  for (const colorScheme of ["light", "dark"] as const) {
    for (const width of [360, 1280]) {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: 800 });
      await held(page, name, `${width}-${colorScheme}`, true);
    }
  }
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize(was);
}

const bare = (pem: string) => pem.replace(/-----[^-]+-----|\s/g, "");

const THEM = "https://sso.northwind.example/metadata";
const SIGN_IN = "https://sso.northwind.example/sign-in";
const metadata = (certificate: string) =>
  `<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="${THEM}"><md:IDPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol"><md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:X509Data><ds:X509Certificate>${bare(certificate)}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor><md:SingleSignOnService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect" Location="${SIGN_IN}"/></md:IDPSSODescriptor></md:EntityDescriptor>`;

test("a company's own server by SAML is set up, its certificates come and go, and it is removed", async ({
  hallkeep,
  device: _,
  page,
}) => {
  test.setTimeout(180_000);
  const { home } = await northwind(hallkeep, page);
  const [first, next] = [pair("sso.northwind.example"), pair("sso.northwind.example")];
  const panel = beside(page);

  await page.goto(`${home}/settings?open=outside-logins`);
  await panel.getByText("More", { exact: true }).click();
  await page.getByRole("button", { name: "Your company's own server, by SAML" }).click();
  await expect(panel).toContainText("For Entra ID, Okta, Google Workspace");
  await page.getByRole("button", { name: "Add it, turned off" }).click();
  await expect(panel).toContainText("Give what stands on the button.");
  await page.getByRole("textbox", { name: "What stands on the button" }).fill("Northwind");
  await page.getByRole("button", { name: "Add it, turned off" }).click();

  // Ours first, then theirs.
  await expect(panel).toContainText("Put these into your server");
  await expect(panel).toContainText("Off. Not everything of your server is here yet.");
  await expect(panel.getByRole("list", { name: "For your server", exact: true })).toContainText(
    "/outside/saml/",
  );
  await shown(page, "saml-missing");
  const theirs = page.getByRole("textbox", {
    name: "Its metadata: the link, or the text of the file",
  });
  await theirs.fill(metadata(first.cert));
  await page.getByRole("button", { name: "Read it" }).click();
  await expect(panel).toContainText(`It calls itself ${THEM}.`);
  await expect(panel).toContainText("is sso.northwind.example your company's?");
  await expect(panel).toContainText("It signs with one certificate, good until");
  const saved = async () => {
    const [login] = await hallkeep.database`SELECT issuer, sign_in FROM outside_logins`;
    return login;
  };
  expect((await saved()).issuer).toBeNull();
  await page.getByRole("button", { name: "Save it" }).click();
  await expect(panel).toContainText("Off. Nobody has tried it since it was last changed.");
  expect(await saved()).toEqual({ issuer: THEM, sign_in: SIGN_IN });
  await expect(page.getByRole("link", { name: "Try it with an account of yours" })).toBeVisible();
  // There is no way to turn it on.
  await expect(page.getByRole("button", { name: /Turn on/ })).toHaveCount(0);

  const certificates = panel.getByRole("list", {
    name: "Certificates that Hallkeep takes answers by",
  });
  await expect(certificates.getByRole("listitem")).toHaveCount(1);
  await panel.getByText("Add one", { exact: true }).click();
  await page.getByRole("textbox", { name: "The new certificate" }).fill(next.cert);
  await page.getByRole("button", { name: "Add it" }).click();
  await expect(certificates.getByRole("listitem")).toHaveCount(2);
  await shown(page, "saml-untried");

  // Why it goes is said first, and nothing is ticked beforehand.
  await certificates
    .getByRole("button", { name: /^Take away / })
    .first()
    .click();
  await page.getByRole("button", { name: "Take it away" }).click();
  await expect(certificates).toContainText("Say why.");
  await page.getByRole("radio", { name: "Our server uses another one now" }).check();
  await expect(certificates).toContainText("Nobody is signed out.");
  await shown(page, "saml-take-away");
  await page.getByRole("button", { name: "Take it away" }).click();
  await expect(certificates.getByRole("listitem")).toHaveCount(1);

  // Somebody adds one meanwhile: the list from before does not take it out unseen.
  const at = `${hallkeep.address}/api/v1/organizations/northwind-dental/outside-logins`;
  const [{ id }] = await hallkeep.database`SELECT id FROM outside_logins`;
  const now = await (await page.request.get(`${at}/${id}`)).json();
  const meanwhile = await page.request.patch(`${at}/${id}`, {
    headers: { origin: hallkeep.address },
    data: {
      saml: { certificates: [now.saml.certificates[0].fingerprint, first.cert] },
    },
  });
  expect(meanwhile.ok(), await meanwhile.text()).toBe(true);
  await page.getByRole("textbox", { name: "The new certificate" }).fill(pair("x.example").cert);
  await page.getByRole("button", { name: "Add it" }).click();
  await expect(panel).toContainText("It was changed since you read it");
  // It was read again, and nothing was lost.
  await expect(certificates.getByRole("listitem")).toHaveCount(2);

  await page
    .getByRole("textbox", { name: "The attribute that holds their email address" })
    .fill("mail");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect
    .poll(
      async () => (await hallkeep.database`SELECT address_in FROM outside_logins`)[0]?.address_in,
    )
    .toBe("mail");

  await page.getByRole("button", { name: "Remove Northwind" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("Its settings and its certificates.");
  await page.getByRole("button", { name: "Remove Northwind" }).last().click();
  await expect
    .poll(async () => (await hallkeep.database`SELECT id FROM outside_logins`).length)
    .toBe(0);
});
