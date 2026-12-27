import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import { expect, setUp, test as base } from "./hallkeep.ts";

/** As long as those of real programs, which has to fit on a phone. */
const ABOUT = "/oauth/metadata/the-program-that-wants-to-be-let-in/client.json";

/** A program on this computer that wants to be let in, as an agent's program is. */
class Program {
  readonly verifier = randomBytes(32).toString("base64url");
  came: URL | undefined;
  private constructor(
    readonly server: ReturnType<typeof createServer>,
    readonly at: string,
  ) {}

  static async start(name = "Clerk"): Promise<Program> {
    const server = createServer((request, answer) => {
      const url = new URL(request.url ?? "/", program.at);
      if (url.pathname === ABOUT) {
        const about = { client_id: program.id, client_name: name, redirect_uris: [program.back] };
        answer.setHeader("content-type", "application/json").end(JSON.stringify(about));
        return;
      }
      if (url.pathname === "/callback") program.came = url;
      answer.setHeader("content-type", "text/html").end("<h1>Back in the program</h1>");
    }).listen(0, "127.0.0.1");
    await once(server, "listening");
    const program = new Program(
      server,
      `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    );
    return program;
  }

  get id() {
    return `${this.at}${ABOUT}`;
  }

  get back() {
    return `${this.at}/callback`;
  }

  sends(hallkeep: string, state = "its state"): string {
    const all = new URLSearchParams({
      response_type: "code",
      client_id: this.id,
      redirect_uri: this.back,
      code_challenge: createHash("sha256").update(this.verifier).digest("base64url"),
      code_challenge_method: "S256",
      resource: `${hallkeep}/mcp`,
      state,
    });
    return `${hallkeep}/connect?${all}`;
  }

  async token(hallkeep: string): Promise<string> {
    const body = new URLSearchParams({
      grant_type: "authorization_code",
      code: this.came?.searchParams.get("code") ?? "",
      client_id: this.id,
      redirect_uri: this.back,
      code_verifier: this.verifier,
    });
    const answer = await fetch(`${hallkeep}/mcp/token`, { method: "POST", body });
    expect(answer.status).toBe(200);
    return ((await answer.json()) as { access_token: string }).access_token;
  }
}

const test = base.extend<{ program: Program }>({
  // biome-ignore lint/correctness/noEmptyPattern: Playwright wants the pattern
  program: async ({}, use) => {
    const program = await Program.start();
    await use(program);
    program.server.close();
  },
});

test("a person lets a program in with the keyboard alone, and it comes back by itself", async ({
  hallkeep,
  device: _,
  page,
  program,
}) => {
  await setUp(hallkeep, page);
  await page.goto(program.sends(hallkeep.address));
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(
    "Let a program from 127.0.0.1 work for you?",
  );
  await page.getByRole("button", { name: "Yes, to look only" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading")).toHaveText("Back in the program");
  expect(program.came?.searchParams.get("state")).toBe("its state");

  const token = await program.token(hallkeep.address);
  const call = { jsonrpc: "2.0", id: 1, method: "tools/call" };
  const params = { name: "what_is_here", arguments: {} };
  const answer = await fetch(`${hallkeep.address}/mcp`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${token}`,
      accept: "application/json, text/event-stream",
      "content-type": "application/json",
    },
    body: JSON.stringify({ ...call, params }),
  });
  const said = (await answer.json()) as { result: { structuredContent: { you: { role: string } } } };
  expect(said.result.structuredContent.you.role).toBe("auditor");
});

test("someone who is not signed in does so first, and a no lets nobody in", async ({
  hallkeep,
  device: _,
  page,
  context,
  program,
}) => {
  await setUp(hallkeep, page);
  await context.clearCookies();
  await page.goto(program.sends(hallkeep.address));
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await page.getByRole("button", { name: "No, do not let it in" }).click();
  await expect(page.getByRole("heading")).toHaveText("Back in the program");
  expect(program.came?.searchParams.get("error")).toBe("access_denied");
  const [made] = await hallkeep.database`SELECT count(*)::int AS agents FROM agents`;
  expect(made?.agents).toBe(0);
});

test("a yes to changes long after signing in takes a new sign-in, which leads back", async ({
  hallkeep,
  device: _,
  page,
  program,
}) => {
  await setUp(hallkeep, page);
  await hallkeep.database.unsafe(`SET session_replication_role = replica;
    UPDATE hallkeep.session_proofs SET proven_at = now() - interval '1 hour';
    SET session_replication_role = origin`);
  await page.goto(program.sends(hallkeep.address));
  await page.getByRole("button", { name: "Yes, and to change things too" }).click();
  await page.getByRole("link", { name: "Sign in again" }).click();
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await page.getByRole("button", { name: "Yes, and to change things too" }).click();
  await expect(page.getByRole("heading")).toHaveText("Back in the program");
});

for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [360, 1440]) {
    test(`it can be read at ${width} px in ${colorScheme}`, async ({
      hallkeep,
      device: _,
      page,
      program,
    }) => {
      await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
      await page.setViewportSize({ width, height: width === 360 ? 780 : 900 });
      await setUp(hallkeep, page);
      const look = async (name: string) => {
        const { violations } = await new AxeBuilder({ page }).analyze();
        expect(violations).toEqual([]);
        const wide = await page.evaluate(() => document.documentElement.scrollWidth);
        expect(wide).toBeLessThanOrEqual(width);
        if (process.env.SHOTS === undefined) return;
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({
          path: `shots/${name}-${width}-${colorScheme}.png`,
          fullPage: true,
        });
      };
      await page.goto(program.sends(hallkeep.address));
      await page.getByRole("button", { name: "Yes, to look only" }).click();
      await page.getByText("Back in the program").waitFor();
      // The second time it says that there is one, which goes on unless it is ticked.
      await page.goto(program.sends(hallkeep.address, "again"));
      await expect(page.getByRole("checkbox")).not.toBeChecked();
      await look("connect");
      await hallkeep.database.unsafe(`SET session_replication_role = replica;
        UPDATE hallkeep.session_proofs SET proven_at = now() - interval '1 hour';
        SET session_replication_role = origin`);
      await page.getByRole("button", { name: "Yes, and to change things too" }).click();
      await page.getByText("Sign in again first").waitFor();
      await look("connect-sign-in-again");
      program.server.close();
      program.server.closeAllConnections();
      await page.goto(program.sends(hallkeep.address, "another"));
      await look("connect-not");
    });
  }
}
