// A person's device with a passkey in software, and what they do with it. Nothing here is needed of
// Playwright but its types, so that conformance/ can use it too.

import type { BrowserContext, Page, Request } from "@playwright/test";

/** A device with a fingerprint reader, on which every finger is right until it is told otherwise. */
export class Device {
  private constructor(private readonly send: (method: string, more?: object) => Promise<unknown>) {}

  static async in(context: BrowserContext, page: Page): Promise<Device> {
    const session = await context.newCDPSession(page);
    await session.send("WebAuthn.enable");
    const { authenticatorId } = await session.send("WebAuthn.addVirtualAuthenticator", {
      options: {
        protocol: "ctap2",
        transport: "internal",
        hasResidentKey: true,
        hasUserVerification: true,
        isUserVerified: true,
        automaticPresenceSimulation: true,
      },
    });
    return new Device((method, more = {}) =>
      session.send(method as "WebAuthn.setUserVerified", {
        authenticatorId,
        isUserVerified: true,
        ...more,
      }),
    );
  }

  /** Whether the next finger is the right one. */
  async recognises(yes: boolean) {
    await this.send("WebAuthn.setUserVerified", { isUserVerified: yes });
  }

  /** Another tab has a device of its own in these tests, so its passkeys have to be taken there. */
  async giveAll(to: Device) {
    const { credentials } = (await this.send("WebAuthn.getCredentials")) as {
      credentials: object[];
    };
    for (const credential of credentials) await to.send("WebAuthn.addCredential", { credential });
  }

  async forgetAll() {
    await this.send("WebAuthn.clearCredentials");
  }
}

/** The link that Hallkeep printed. */
export function linkIn(text: string): string {
  const link = text.match(/https?:\S+/)?.[0];
  if (!link) throw new Error(`no link in ${text}`);
  return link;
}

/** Opens a page with all that it needs. Chromium drops what it is loading when a network appears, as
 * Docker's do when containers start, and a page that lost its script does nothing with a passkey. */
async function openWhole(address: string, page: Page) {
  for (let tries = 1; ; tries++) {
    const lost: string[] = [];
    const note = (request: Request) => lost.push(request.failure()?.errorText ?? "no reason");
    page.on("requestfailed", note);
    await page.goto(address).catch((error: Error) => lost.push(error.message));
    page.off("requestfailed", note);
    if (lost.length === 0) return;
    if (tries === 5) throw new Error(`the page did not load whole: ${lost.join(", ")}`);
  }
}

/** Goes through the setup link, on a page that has a device, and then to the page of their apps, where
 * signing out is. */
export async function setUpAt(link: string, page: Page) {
  await openWhole(link, page);
  const organization = page.getByLabel("Your organization's name");
  // The page is made whole on the server: what is not in it now does not come.
  if ((await organization.count()) === 0) {
    const says = await page.locator("body").innerText();
    throw new Error(`no setup form at ${new URL(link).origin}; the page says:\n${says}`);
  }
  await organization.fill("Northwind Dental");
  await page.getByLabel("Your name").fill("Robin Vega");
  await page.getByLabel("Your email address").fill("robin@example.com");
  // By the keyboard: Playwright's mouse lands elsewhere in WebKit.
  await page.getByRole("button", { name: "Make your passkey" }).press("Enter");
  // Whoever prepares many tests has many minutes, and this is not to use them up.
  await page.waitForURL("**/console/northwind-dental", { timeout: 60_000 });
  await page.goto(new URL("/apps", link).href);
}
