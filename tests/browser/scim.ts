// An app that has accounts, and lets Hallkeep look after them by SCIM 2.0. It keeps ids of others as they are sent.

import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";

interface Account {
  id: string;
  externalId?: string;
  userName: string;
  active: boolean;
  name?: { givenName?: string; familyName?: string; formatted?: string };
  displayName?: string;
  emails: { value: string }[];
}

/** An account as somebody made it by hand in the app. */
export const by = (address: string, name: string, more: Partial<Account> = {}): Omit<Account, "id"> => ({
  userName: address,
  active: true,
  displayName: name,
  name: { formatted: name },
  emails: [{ value: address }],
  ...more,
});

export class AccountsApp {
  accounts: Account[] = [];
  token = "a token of the app";
  /** How many it says that it has beside those that it shows. */
  hides = 0;
  /** What it answers in place of anything else. */
  fails: number | undefined;
  /** Each other token that was sent here. */
  readonly strangers: string[] = [];
  /** Makes no account, as when no seat is left. */
  makesNone = false;
  /** With each change that it was asked for. */
  readonly writes: string[] = [];
  private made = 0;

  private constructor(private readonly server: Server) {}

  static async open(accounts: Omit<Account, "id">[] = []): Promise<AccountsApp> {
    const server = createServer();
    const app = new AccountsApp(server);
    for (const one of accounts) app.add(one);
    server.on("request", (request, response) => {
      let body = "";
      request.on("data", (text) => {
        body += text;
      });
      request.on("end", () => {
        const said = request.headers.authorization ?? "";
        const sent = said === `Bearer ${app.token}`;
        if (!sent) app.strangers.push(said);
        const address = new URL(request.url ?? "/", "http://app");
        const [status, answer] =
          app.fails !== undefined
            ? [app.fails, {}]
            : sent
              ? app.answers(request.method ?? "GET", address, body)
              : [401, {}];
        response.writeHead(status, { "content-type": "application/scim+json" });
        response.end(status === 204 ? undefined : JSON.stringify(answer));
      });
    });
    await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
    return app;
  }

  get address(): string {
    return `http://127.0.0.1:${(this.server.address() as AddressInfo).port}/scim/v2`;
  }

  close() {
    this.server.close();
    this.server.closeAllConnections();
  }

  private add(account: Omit<Account, "id">): Account {
    this.made += 1;
    const one = { ...account, id: `account-${this.made}` };
    this.accounts.push(one);
    return one;
  }

  private answers(method: string, address: URL, body: string): [number, object] {
    const id = address.pathname.replace(/^\/scim\/v2\/Users\/?/, "");
    if (method !== "GET") this.writes.push(`${method} ${id}`);
    if (id === "" && method === "GET") return [200, this.lists(address.searchParams)];
    if (id === "" && this.makesNone) return [400, { detail: "no seat is left" }];
    if (id === "") return [201, this.add(JSON.parse(body))];
    const one = this.accounts.find((account) => account.id === id);
    // With what makes it the app's own word: a bare 404 can come from anything on the way.
    if (one === undefined) {
      return [404, { schemas: ["urn:ietf:params:scim:api:messages:2.0:Error"], status: "404" }];
    }
    if (method === "DELETE") {
      this.accounts = this.accounts.filter((account) => account !== one);
      return [204, {}];
    }
    if (method === "PATCH") {
      for (const { path, value } of JSON.parse(body).Operations) {
        const [first, inner] = path.split(".");
        const at = one as unknown as Record<string, unknown>;
        at[first] = inner === undefined ? value : { ...(at[first] as object), [inner]: value };
      }
    }
    return [200, one];
  }

  private lists(asked: URLSearchParams): object {
    const [name, said] = (asked.get("filter") ?? "").split(" eq ");
    const value = said === undefined ? undefined : JSON.parse(said).toLowerCase();
    const found = this.accounts.filter((one) => {
      if (value === undefined) return true;
      if (name === "emails.value") return one.emails.some((email) => email.value.toLowerCase() === value);
      return String(one[name as keyof Account] ?? "").toLowerCase() === value;
    });
    const from = Number(asked.get("startIndex") ?? 1) - 1;
    const page = found.slice(from, from + Number(asked.get("count") ?? 100));
    return {
      schemas: ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
      totalResults: found.length + (value === undefined ? this.hides : 0),
      startIndex: from + 1,
      itemsPerPage: page.length,
      Resources: page,
    };
  }
}
