// What Home Assistant is given before it starts: its configuration, and the integration auth_oidc.

import { expect, type Page } from "@playwright/test";
import { appUrl, compose } from "./common.ts";

/** Of the admin of its own, local-admin. */
export const password = "seven-green-boats-4711";

const release = "https://github.com/christiaangoossens/hass-oidc-auth/releases/download/v1.4.0/hass-oidc-auth.zip";

/** configuration.yaml, with each setting of the template under auth_oidc. A dot is one step down. */
export function configuration(values: Record<string, string>): string {
  const tree: Record<string, unknown> = {};
  for (const [field, value] of Object.entries(values)) {
    const [first, second] = field.split(".");
    if (second) (tree[first!] ??= {}) && ((tree[first!] as Record<string, string>)[second] = value);
    else tree[first!] = value;
  }
  const yaml = (value: unknown) => (String(value).startsWith("[") ? String(value) : JSON.stringify(value));
  const under = Object.entries(tree).flatMap(([name, value]) =>
    typeof value === "object"
      ? [`  ${name}:`, ...Object.entries(value as object).map(([inner, one]) => `    ${inner}: ${yaml(one)}`)]
      : [`  ${name}: ${yaml(value)}`],
  );
  return [
    "default_config:",
    // Home Assistant takes nothing from a proxy that it was not told of.
    "http:",
    "  use_x_forwarded_for: true",
    "  trusted_proxies: [10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16]",
    "auth_oidc:",
    ...under,
    "  network:",
    "    tls_ca_path: /certs/ca.crt",
    "",
  ].join("\n");
}

/** Before the start: Home Assistant reads `http` from configuration.yaml at its first one only. */
export function putsIn(configuration: string) {
  const prepare = [
    "mkdir -p /config/custom_components/auth_oidc",
    `[ -e /config/custom_components/auth_oidc/manifest.json ] || curl -sSL ${release} -o /tmp/auth_oidc.zip`,
    "[ ! -e /tmp/auth_oidc.zip ] || unzip -oq /tmp/auth_oidc.zip -d /config/custom_components/auth_oidc",
    'printf %s "$1" > /config/configuration.yaml',
  ].join(" && ");
  compose("run", "--rm", "--no-deps", "-T", "--entrypoint", "sh", "app", "-c", prepare, "sh", configuration);
}

/** Asked as its own pages ask: over a socket, with the token that the page has or with this one. */
export const asks = (page: Page, message: Record<string, unknown>, token?: string) =>
  page.evaluate(async ([message, token]) => {
    const access_token = token ?? JSON.parse(localStorage.getItem("hassTokens") ?? "{}").access_token;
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
  }, [message, token] as const);

/** An owner of Home Assistant's own, made as its first screen makes one, and the rest of the set-up. */
export async function setsItUp(page: Page) {
  const { statuses, token } = await page.evaluate(
    async ([origin, password]) => {
      const post = async (path: string, body: unknown, token?: string, form?: boolean) => {
        const headers: Record<string, string> = form ? {} : { "content-type": "application/json" };
        if (token) headers.authorization = `Bearer ${token}`;
        const answer = await fetch(path, { method: "POST", headers, body: form ? new URLSearchParams(body as Record<string, string>) : JSON.stringify(body) });
        return { status: answer.status, body: await answer.json().catch(() => null) };
      };
      const client = `${origin}/`;
      const user = await post("/api/onboarding/users", { client_id: client, name: "Local admin", username: "local-admin", password, language: "en" });
      const token = (await post("/auth/token", { grant_type: "authorization_code", code: user.body?.auth_code, client_id: client }, undefined, true)).body?.access_token;
      const steps = [
        await post("/api/onboarding/core_config", {}, token),
        await post("/api/onboarding/analytics", {}, token),
        await post("/api/onboarding/integration", { client_id: client, redirect_uri: `${client}?auth_callback=1` }, token),
      ];
      return { statuses: [user.status, ...steps.map((one) => one.status)], token };
    },
    [appUrl, password] as const,
  );
  expect(statuses).toEqual([200, 200, 200, 200]);
  // It takes its settings for the proxy back five minutes after the first start, unless an admin confirms them.
  await asks(page, { type: "http/config/promote" }, token);
}
