// The real program over an empty database of its own, and a browser with a passkey in software.

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:net";
import { fileURLToPath } from "node:url";
import { type BrowserContext, test as base, expect, type Page } from "@playwright/test";
import postgres from "postgres";

const program = fileURLToPath(new URL("../../target/debug/hallkeep", import.meta.url));
const server = process.env.HALLKEEP_TEST_DATABASE_URL;
if (!server) throw new Error("HALLKEEP_TEST_DATABASE_URL is not set. Run scripts/test-browser.");

export class Hallkeep {
  private process: ChildProcess | undefined;
  private printed = "";

  private constructor(
    private readonly env: NodeJS.ProcessEnv,
    readonly address: string,
    readonly database: postgres.Sql,
  ) {}

  static async start(): Promise<Hallkeep> {
    // scripts/test-postgres removes a database with such a name when a test left it behind.
    const time = Date.now().toString(16).padStart(12, "0");
    const name = `hallkeep_test_${time}7${randomBytes(10).toString("hex").slice(1)}`;
    const admin = postgres(server as string, { max: 1 });
    await admin.unsafe(`CREATE DATABASE ${name}`);
    await admin.end();
    const url = new URL(server as string);
    url.pathname = `/${name}`;
    const port = await freePort();
    const address = `http://localhost:${port}`;
    const env = {
      ...process.env,
      HALLKEEP_DATABASE_URL: url.href,
      HALLKEEP_KEY_RING: ringLine(),
      HALLKEEP_LISTEN: `127.0.0.1:${port}`,
      HALLKEEP_PUBLIC_ADDRESS: address,
    };
    const database = postgres(url.href, { max: 1, connection: { search_path: "hallkeep" } });
    const hallkeep = new Hallkeep(env, address, database);
    await hallkeep.serve();
    return hallkeep;
  }

  private async serve() {
    const child = spawn(program, ["serve"], { env: this.env, stdio: ["ignore", "pipe", "pipe"] });
    this.process = child;
    child.stdout.on("data", (text) => {
      this.printed += text;
    });
    let log = "";
    await new Promise<void>((started, failed) => {
      child.stderr.on("data", (text) => {
        log += text;
        if (log.includes("Hallkeep has started.")) started();
      });
      child.on("exit", () => failed(new Error(log)));
    });
  }

  /** The setup link that it printed when it started. */
  async setupLink(): Promise<string> {
    await expect.poll(() => this.printed).toContain("/setup/");
    return linkIn(this.printed);
  }

  run(...command: string[]): string {
    return execFileSync(program, command, { env: this.env, encoding: "utf8" });
  }

  /** Makes a key, so that the commands after this one can change what is in the organization. */
  manage() {
    this.env.HALLKEEP_KEY = JSON.parse(this.run("key", "create", "--owner", "--json")).secret;
    this.env.HALLKEEP_SERVER = this.address;
  }

  recoveryLink(): string {
    return linkIn(this.run("recover-owner"));
  }

  async stop() {
    const child = this.process;
    if (child && child.exitCode === null) {
      child.kill();
      await once(child, "exit");
    }
    const name = new URL(this.env.HALLKEEP_DATABASE_URL as string).pathname.slice(1);
    await this.database.end();
    const admin = postgres(server as string, { max: 1 });
    await admin.unsafe(`DROP DATABASE ${name} WITH (FORCE)`);
    await admin.end();
  }
}

function linkIn(text: string): string {
  const link = text.match(/http:\S+/)?.[0];
  if (!link) throw new Error(`no link in ${text}`);
  return link;
}

function ringLine(): string {
  const folder = execFileSync("mktemp", ["-d"], { encoding: "utf8" }).trim();
  execFileSync(program, ["key-ring", "new", `${folder}/ring`]);
  const line = execFileSync("cat", [`${folder}/ring`], { encoding: "utf8" });
  execFileSync("rm", ["-r", folder]);
  return line;
}

async function freePort(): Promise<number> {
  const probe = createServer().listen(0, "127.0.0.1");
  await once(probe, "listening");
  const address = probe.address();
  probe.close();
  await once(probe, "close");
  if (address === null || typeof address === "string") throw new Error("no port");
  return address.port;
}

/** A device with a fingerprint reader, on which every finger is right until it is told otherwise. */
export class Device {
  private constructor(
    private readonly send: (method: string, more?: object) => Promise<unknown>,
  ) {}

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

interface Fixtures {
  hallkeep: Hallkeep;
  device: Device;
  /** What the browser complained of, such as something the content security policy stopped. */
  complaints: string[];
}

export const test = base.extend<Fixtures>({
  // biome-ignore lint/correctness/noEmptyPattern: Playwright reads what is asked for from here.
  hallkeep: async ({}, use) => {
    const hallkeep = await Hallkeep.start();
    await use(hallkeep);
    await hallkeep.stop();
  },
  device: async ({ context, page }, use) => {
    await use(await Device.in(context, page));
  },
  complaints: [
    async ({ page }, use) => {
      const complaints: string[] = [];
      page.on("pageerror", (error) => complaints.push(error.message));
      page.on("console", (message) => {
        // An answer that is a refusal is one of these too, and tests ask for some.
        const refusal = message.text().startsWith("Failed to load resource");
        if (message.type() === "error" && !refusal) complaints.push(message.text());
      });
      await use(complaints);
      expect(complaints).toEqual([]);
    },
    { auto: true },
  ],
});

/** Leaves them on the page of their apps, where signing out is. */
export async function setUp(hallkeep: Hallkeep, page: Page) {
  await page.goto(await hallkeep.setupLink());
  await page.getByLabel("Your organization's name").fill("Northwind Dental");
  await page.getByLabel("Your name").fill("Robin Vega");
  await page.getByLabel("Your email address").fill("robin@example.com");
  await page.getByRole("button", { name: "Make your passkey" }).click();
  await expect(page).toHaveURL(`${hallkeep.address}/console/northwind-dental`);
  await page.goto(`${hallkeep.address}/apps`);
}

export { expect };
