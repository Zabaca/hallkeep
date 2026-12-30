// The integration auth_oidc knows people by a hash of the issuer and the id. With another issuer everybody would get
// a second account without a word, so the move forbids it new ones first, and changes its file of accounts.

import { readFileSync } from "node:fs";
import { type Browser, expect, type Page } from "@playwright/test";
import { answers, appUrl, browserSettings, compose, inside, root } from "../common.ts";
import { configuration, password, putsIn, setsItUp } from "../home-assistant.ts";
import { idsOfAll } from "./authentik.ts";
import { type Connection, filled, type Moved } from "./moved.ts";

/** Asked as its own pages ask: over a socket, with the token that the page has. */
const asks = (page: Page, message: Record<string, unknown>) =>
  page.evaluate(async (message) => {
    const { access_token } = JSON.parse(localStorage.getItem("hassTokens") ?? "{}");
    const socket = new WebSocket(`wss://${location.host}/api/websocket`);
    return new Promise<Record<string, unknown> | null>((done, failed) => {
      socket.onerror = () => failed(new Error("the socket failed"));
      socket.onmessage = ({ data }) => {
        const said = JSON.parse(data);
        if (said.type === "auth_required") socket.send(JSON.stringify({ type: "auth", access_token }));
        if (said.type === "auth_invalid") failed(new Error(said.message));
        if (said.type === "auth_ok") socket.send(JSON.stringify({ id: 1, ...message }));
        if (said.type === "result") {
          socket.close();
          if (said.success) done(said.result);
          else failed(new Error(said.error.message));
        }
      };
    });
  }, message);

/** As docs/moving says it. */
async function changes(from: Connection, to: Connection) {
  const ids = (await idsOfAll()).join("\n");
  compose("stop", "app");
  const script = readFileSync(`${root}/docs/moving/home-assistant.py`, "utf8");
  const words = ["python3", "-c", script, "/config/.storage/auth", from.issuer, to.issuer];
  const run = 'printf %s "$1" > /tmp/ids; shift; "$@" < /tmp/ids';
  console.log(compose("run", "--rm", "--no-deps", "-T", "--entrypoint", "sh", "app", "-c", run, "sh", ids, ...words));
  compose("up", "--detach", "app");
}

export default async (browser: Browser): Promise<Moved> => {
  const admin = await (await browser.newContext(browserSettings)).newPage();
  let made = false;
  return {
    known: "hashed_user_id",
    isPublic: true,
    atHand: [
      "Its folder /config is the volume hk36-home-assistant_app. A shell in it, with python3, also while Home Assistant is stopped:",
      "  docker run --rm --interactive --tty --volume hk36-home-assistant_app:/config --entrypoint sh ghcr.io/home-assistant/home-assistant:2026.12.3",
      `Without any login server: local-admin, ${password}.`,
      "Kim has it in German, and Lee does not.",
    ],
    back: `${appUrl}/auth/oidc/callback`,
    connect: async (connection) => {
      const settings: Record<string, string> = { ...filled("home-assistant", connection), display_name: "the company" };
      if (made) settings["features.require_existing_user"] = "true";
      putsIn(configuration(settings));
      compose("up", "--detach", "--quiet-pull", "app");
      if (made) compose("restart", "app");
      await answers(admin, "/manifest.json");
      if (!made) await setsItUp(admin);
      made = true;
    },
    signIn: async (page) => {
      await answers(page, "/manifest.json");
      await page.evaluate(() => localStorage.clear());
      const [link, button] = (["link", "button"] as const).map((role) => page.getByRole(role, { name: /Login with/ }));
      const login = link!.or(button!);
      // The page may be on its way elsewhere by itself, which cuts off a visit begun meanwhile. And Home Assistant
      // answers some time before the integration is loaded: until then its page knows of no login server.
      await expect(async () => {
        await page.goto(appUrl);
        await login.waitFor({ timeout: 10_000 });
      }).toPass({ timeout: 3 * 60_000 });
      await login.click();
    },
    isIn: async (page) => {
      await page.waitForURL((url) => url.origin === appUrl);
      const has = () => page.evaluate(() => localStorage.getItem("hassTokens") !== null).catch(() => false);
      return expect.poll(has, { timeout: 30_000 }).toBe(true).then(
        () => "",
        () => page.locator("body").innerText(),
      );
    },
    leaves: async (page) => {
      await asks(page, { type: "frontend/set_user_data", key: "language", value: { language: "de" } });
    },
    finds: async (page) => {
      const kept = await asks(page, { type: "frontend/get_user_data", key: "language" });
      return (kept?.value as { language?: string } | null)?.language === "de";
    },
    everybody: async () => {
      // It writes the file a little after a change.
      await admin.waitForTimeout(5_000);
      const { users } = JSON.parse(inside("app", "cat", "/config/.storage/auth")).data;
      const people = users.filter((one: { system_generated: boolean }) => !one.system_generated);
      return people.map((one: { id: string; name: string }) => `${one.id} ${one.name}`).sort();
    },
    besides: { refuses: "This account is not allowed to log in", there: changes, back: changes },
  };
};
