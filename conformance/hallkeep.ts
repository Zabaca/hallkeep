// The Hallkeep that is judged: setting it up, and what a person in a browser does with it.

import { execFileSync } from "node:child_process";
import { chromium, type Page } from "@playwright/test";
import { Device, linkIn, setUpAt } from "../tests/browser/device.ts";
import type { Visit } from "./suite.ts";

export const ISSUER = "https://login.example.com";
export const SUITE = "https://suite.example.com";

const PERSON = "robin@example.com";

function compose(...words: string[]): string {
  return execFileSync("docker", ["compose", ...words], { cwd: import.meta.dir, encoding: "utf8" });
}

/** A browser that finds both addresses at the proxy, whose certificates nobody has vouched for. */
export async function openBrowser() {
  const port = process.env.CONFORMANCE_PROXY_PORT ?? 18443;
  return chromium.launch({
    args: [
      `--host-resolver-rules=MAP *.example.com:443 127.0.0.1:${port}`,
      "--ignore-certificate-errors",
    ],
  });
}

export async function setUp(page: Page) {
  await Device.in(page.context(), page);
  // Made anew, since the one that it printed when it started is not there yet at once.
  const link = await until(() =>
    linkIn(compose("exec", "-T", "hallkeep", "hallkeep", "setup-link")),
  );
  await setUpAt(link, page);
  // Nobody can show yet that an address is theirs (ticket 13), and the suite looks at `email`.
  const verified = "UPDATE hallkeep.person_emails SET verified_at = now()";
  compose("exec", "-T", "postgres", "psql", "--username=hallkeep", "--quiet", "-c", verified);
}

async function until<T>(what: () => T): Promise<T> {
  for (let left = 60; ; left -= 1) {
    try {
      return what();
    } catch (error) {
      if (left === 0) throw error;
      await Bun.sleep(1000);
    }
  }
}

const key: string[] = [];

/** The command, at the machine itself. */
function run(...words: string[]): string {
  return compose("exec", "-T", ...key, "hallkeep", "hallkeep", ...words);
}

/** Adds two apps that the person may open, and gives what the suite has to know of them. */
export function addApps(base: string) {
  const { secret } = JSON.parse(run("key", "create", "--owner", "--json"));
  key.push("-e", `HALLKEEP_KEY=${secret}`);
  const add = (name: string) => {
    // The plan's apps have a secret and no PKCE.
    const words = ["app", "add", name, "--redirect", `${base}/callback`, "--no-pkce", "--json"];
    words.push("--offline-access", "--logout", `${base}/post_logout_redirect`);
    const { client_id, client_secret } = JSON.parse(run(...words)).settings;
    run("access", "grant", "--app", name, "--person", PERSON);
    return { client_id, client_secret };
  };
  const client = add("first");
  return { client, client_secret_post: client, client2: add("second") };
}

/** From now on the first app is told there when someone signs out. A module that does not ask for that
 * takes it as a fault. */
export function tellSignOut(address: string) {
  run("app", "change", "first", "--tell-sign-out", address);
}

/** Whether both apps get in the ID token too what the scopes `profile` and `email` ask for. */
export function putProfileInIdToken(on: boolean) {
  for (const name of ["first", "second"]) {
    run("app", "change", name, "--profile-in-id-token", String(on));
  }
}

/** What Hallkeep showed the person last. */
export interface Shown {
  heading: string;
  picture: Buffer;
  at: number;
}

/**
 * Goes where the suite sends the browser, as a person would: they use their passkey when they are
 * asked for it, and say yes when they are asked whether to sign out. Ends back at the suite, or on a
 * page of Hallkeep that leads nowhere.
 */
export async function go(page: Page, visit: Visit): Promise<Shown | undefined> {
  if (visit.method === "POST") await post(page, visit.url);
  else await page.goto(visit.url);
  let shown: Shown | undefined;
  let signedOut = false;
  while (page.url().startsWith(ISSUER)) {
    const heading = await page.getByRole("heading", { level: 1 }).innerText();
    shown = { heading, picture: await page.screenshot(), at: Date.now() };
    const passkey = page.getByRole("button", { name: "Use your passkey" });
    const signOut = page.getByRole("button", { name: "Yes, sign me out" });
    const back = page.getByRole("link", { name: /^Go back to / });
    // Whoever has just signed out does not sign in again on the page that says so.
    const next = signedOut ? back : passkey.or(signOut);
    if (!(await next.isVisible())) return shown;
    signedOut ||= await signOut.isVisible();
    const from = page.url();
    await next.click();
    await page.waitForURL((url) => url.href !== from);
  }
  // The suite's page tells the suite what came back.
  await page.waitForLoadState("networkidle");
  return shown;
}

/** From a page of another site, as an app would. */
async function post(page: Page, address: string) {
  await page.goto("about:blank");
  await page.evaluate((address) => {
    const url = new URL(address);
    const form = document.createElement("form");
    form.method = "post";
    form.action = url.origin + url.pathname;
    for (const [name, value] of url.searchParams) {
      const input = document.createElement("input");
      Object.assign(input, { type: "hidden", name, value });
      form.append(input);
    }
    document.body.append(form);
    form.submit();
  }, address);
  await page.waitForURL((url) => url.protocol === "https:");
}
