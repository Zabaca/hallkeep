// The real program over an empty database of its own, and a browser with a passkey in software.

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { fileURLToPath } from "node:url";
import { test as base, expect, type Page } from "@playwright/test";
import postgres from "postgres";
import { Device, linkIn, setUpAt } from "./device.ts";

const program = fileURLToPath(new URL("../../target/debug/hallkeep", import.meta.url));
const server = process.env.HALLKEEP_TEST_DATABASE_URL;
if (!server) throw new Error("HALLKEEP_TEST_DATABASE_URL is not set. Run scripts/test-browser.");

export class Hallkeep {
  private process: ChildProcess | undefined;
  private printed = "";
  private log = "";

  private constructor(
    private readonly env: NodeJS.ProcessEnv,
    readonly address: string,
    readonly database: postgres.Sql,
  ) {}

  /** `more` is settings beside those that it needs. */
  static async start(more: NodeJS.ProcessEnv = {}): Promise<Hallkeep> {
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
      // The program that a test has let in says who it is there.
      HALLKEEP_OUTGOING_NETWORKS: "127.0.0.0/8",
      HALLKEEP_PROGRAM_NETWORKS: "127.0.0.0/8",
      ...more,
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
    // Only of this start, since it says so again after each.
    let log = "";
    await new Promise<void>((started, failed) => {
      child.stderr.on("data", (text) => {
        log += text;
        this.log += text;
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

  /** Runs a command that a person has to allow, and gives the page where they do. */
  asks(...command: string[]): string {
    try {
      this.run(...command);
    } catch (error) {
      const { status, stdout } = error as { status: number; stdout: string };
      // What the change is about can have an address too.
      const page = /https?:\/\/\S+\/approvals\/\S+/.exec(stdout)?.[0];
      if (status === 9 && page !== undefined) return page;
      throw error;
    }
    throw new Error(`${command.join(" ")} waited for nobody`);
  }

  /** Makes a key, so that the commands after this one can change what is in the organization, which
   * has to be named when there are several. */
  manage(...organization: string[]) {
    const which = organization.flatMap((name) => ["--organization", name]);
    const made = this.run("key", "create", "--owner", "--json", ...which);
    this.env.HALLKEEP_KEY = JSON.parse(made).secret;
    this.env.HALLKEEP_SERVER = this.address;
  }

  recoveryLink(): string {
    return linkIn(this.run("recover-owner"));
  }

  /** What the program logged, and what its database is doing at this moment. */
  async evidence(): Promise<string> {
    const name = new URL(this.env.HALLKEEP_DATABASE_URL as string).pathname.slice(1);
    // Its own connection, because the test's may be the one that waits.
    const admin = postgres(server as string, { max: 1 });
    const doing = await admin`
      SELECT pid, state, wait_event_type, wait_event, pg_blocking_pids(pid) AS waits_for,
        now() - xact_start AS in_transaction, now() - query_start AS since, query
      FROM pg_stat_activity WHERE datname = ${name} ORDER BY xact_start`;
    await admin.end();
    const at = new Date().toISOString();
    return `${this.log}\nPostgres at ${at}:\n${JSON.stringify(doing, null, 2)}\n`;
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

interface Fixtures {
  hallkeep: Hallkeep;
  device: Device;
  /** What the browser complained of, such as something the content security policy stopped. */
  complaints: string[];
}

export const test = base.extend<Fixtures>({
  // biome-ignore lint/correctness/noEmptyPattern: Playwright reads what is asked for from here.
  hallkeep: async ({}, use, info) => {
    const hallkeep = await Hallkeep.start();
    await use(hallkeep);
    if (info.status !== info.expectedStatus) {
      await writeFile(info.outputPath("program.txt"), await hallkeep.evidence());
    }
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
  await setUpAt(await hallkeep.setupLink(), page);
}

export { expect };
