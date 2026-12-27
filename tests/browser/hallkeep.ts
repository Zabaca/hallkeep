// The real program over an empty database of its own, and a browser with a passkey in software.

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { type AddressInfo, connect, createServer, type Socket } from "node:net";
import { fileURLToPath } from "node:url";
import { test as base, expect, type Page } from "@playwright/test";
import postgres from "postgres";
import { Device, linkIn, setUpAt } from "./device.ts";
import { Mailbox } from "./post.ts";

const program = fileURLToPath(new URL("../../target/debug/hallkeep", import.meta.url));
const server = process.env.HALLKEEP_TEST_DATABASE_URL;
if (!server) throw new Error("HALLKEEP_TEST_DATABASE_URL is not set. Run scripts/test-browser.");

export class Hallkeep {
  private process: ChildProcess | undefined;
  private printed = "";
  private log = "";
  /** The port that the program took, which its log names. */
  private port = 0;

  private constructor(
    private readonly env: NodeJS.ProcessEnv,
    readonly address: string,
    readonly database: postgres.Sql,
    readonly mailbox: Mailbox,
    private readonly front: Front,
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
    const front = await Front.open();
    const address = `http://localhost:${front.port}`;
    const mailbox = await Mailbox.open();
    const env = {
      ...process.env,
      HALLKEEP_MAIL_HOST: "127.0.0.1",
      HALLKEEP_MAIL_PORT: `${mailbox.port}`,
      HALLKEEP_MAIL_SECURITY: "none",
      HALLKEEP_MAIL_SENDER: "login@example.com",
      HALLKEEP_DATABASE_URL: url.href,
      HALLKEEP_KEY_RING: ringLine(),
      HALLKEEP_LISTEN: "127.0.0.1:0",
      HALLKEEP_PUBLIC_ADDRESS: address,
    };
    const database = postgres(url.href, { max: 1, connection: { search_path: "hallkeep" } });
    const hallkeep = new Hallkeep(env, address, database, mailbox, front);
    await hallkeep.serve();
    front.passTo(hallkeep.port);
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
        // The whole line, or the number could be cut short.
        const port = /Hallkeep has started\..* listening=127\.0\.0\.1:(\d+)\n/.exec(log)?.[1];
        if (port === undefined) return;
        this.port = Number(port);
        started();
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

  /** Makes a key, so that the commands after this one can change what is in the organization, which
   * has to be named when there are several. They ask the program itself: while one runs, nothing
   * else here does, so nothing would be passed on. */
  manage(...organization: string[]) {
    const which = organization.flatMap((name) => ["--organization", name]);
    const made = this.run("key", "create", "--owner", "--json", ...which);
    this.env.HALLKEEP_KEY = JSON.parse(made).secret;
    this.env.HALLKEEP_SERVER = `http://127.0.0.1:${this.port}`;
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
    this.mailbox.close();
    this.front.close();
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

/**
 * The address that a test knows Hallkeep by. The program takes a port of its own, which only its
 * log names, and has to be told its public address before that. So this holds a port from the
 * first and passes every connection on, as a proxy in front of it does. A port that is looked for
 * and let go can be taken by another before the program has it.
 */
class Front {
  private to = 0;
  private readonly open = new Set<Socket>();
  private readonly server = createServer((from) => {
    const on = connect(this.to, "127.0.0.1");
    for (const [one, other] of [
      [from, on],
      [on, from],
    ] as const) {
      this.open.add(one);
      one.on("error", () => other.destroy());
      one.on("close", () => {
        this.open.delete(one);
        other.end();
      });
      one.pipe(other);
    }
  });

  static async open(): Promise<Front> {
    const front = new Front();
    front.server.listen(0, "127.0.0.1");
    await once(front.server, "listening");
    return front;
  }

  get port(): number {
    return (this.server.address() as AddressInfo).port;
  }

  passTo(port: number) {
    this.to = port;
  }

  close() {
    this.server.close();
    for (const one of this.open) one.destroy();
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
