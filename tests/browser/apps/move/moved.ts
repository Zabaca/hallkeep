// What is to be said of an app that is moved: how it is connected, and what somebody has in it.

import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { appUrl, compose, root } from "../common.ts";

/** What a login server says of itself and of the app, by the names that templates/apps has for them. */
export type Connection = Record<"issuer" | "client_id" | "client_secret" | "discovery_address", string> &
  Record<string, string>;

export interface Moved {
  /** What authentik tells the app as the id of a person: `sub_mode` there. */
  known: string;
  /** Where the app has them come back to, which stays when it is moved. */
  back: string;
  /** Whether it takes only an address that was shown to be theirs. */
  verified?: boolean;
  /** Whether it is connected without a secret. */
  isPublic?: boolean;
  /** Whether it cannot use PKCE. */
  withoutPkce?: boolean;
  /** Starts the app, or starts it anew, with this connection. Between the two login servers only this is another. */
  connect: (connection: Connection) => Promise<void>;
  /** From the app's sign-in page to the login server's. */
  signIn: (page: Page, email: string) => Promise<void>;
  /** After the way back: whether they are in, or what the app says instead. */
  isIn: (page: Page) => Promise<string>;
  /** Leaves something in the app that is theirs alone. */
  leaves: (page: Page) => Promise<void>;
  /** Whether it is there. */
  finds: (page: Page) => Promise<boolean>;
  /** A group at authentik that Kim is in and Lee is not, and whether somebody can do more in the app by it. The app is
   * given its name as `leads` of the connection. */
  leads?: { group: string; does: (page: Page) => Promise<boolean> };
  /** For whoever moves it by hand, with `--stop`: how the app is run here, and what Kim has in it. Never what the guide
   * has to say. */
  atHand?: string[];
  /** What has to be done in the app beside its settings. Until then it says `refuses` to whoever was in it before. */
  besides?: {
    refuses: string;
    there: (from: Connection, to: Connection) => Promise<void>;
    back: (from: Connection, to: Connection) => Promise<void>;
  };
  /** Everybody whom the app knows, as it has them. */
  everybody: () => Promise<string[]> | string[];
}

/** The settings that the template of the app has and that it needs, filled in. */
export function filled(app: string, connection: Connection): Record<string, string> {
  const template = JSON.parse(readFileSync(`${root}/templates/apps/${app}.json`, "utf8"));
  const { settings } = template.connections.find((one: { type: string }) => one.type === "oidc");
  const values: Record<string, string> = { ...connection, app_url: appUrl };
  return Object.fromEntries(
    settings
      .filter((one: { optional?: boolean }) => one.optional !== true)
      .map((one: { field: string; value: string }) => [
        one.field,
        one.value.replace(/\{([a-z_]+)\}/g, (all, name) => {
          // A value with braces of its own, as JSON has them, is no blank.
          if (name in values && !values[name]) throw new Error(`the login server gave no ${name}`);
          return values[name] ?? all;
        }),
      ]),
  );
}

/** Starts the app anew with these variables. */
export function startWith(variables: Record<string, string>) {
  Object.assign(process.env, variables);
  compose("up", "--detach", "--quiet-pull", "app");
}

/** The app's own answer, asked from the page, with the session that the page has. */
export async function api(page: Page, method: string, path: string, body?: unknown, headers = {}) {
  return page.evaluate(
    async ([method, path, body, headers]) => {
      const answer = await fetch(path, {
        method,
        headers: { "content-type": "application/json", ...headers },
        body: body === "" ? undefined : body,
      });
      return { status: answer.status, body: await answer.json().catch(() => null) };
    },
    [method, path, body === undefined ? "" : JSON.stringify(body), headers] as const,
  );
}
