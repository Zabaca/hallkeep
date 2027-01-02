// The real program over an empty database of its own, and a browser with a passkey in software.

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { createCipheriv, createDecipheriv, randomBytes, randomUUID } from "node:crypto";
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { type AddressInfo, connect, createServer, type Server, type Socket } from "node:net";
import { fileURLToPath } from "node:url";
import { test as base, expect, type Page } from "@playwright/test";
import postgres from "postgres";
import { Device, linkIn, setUpAt } from "./device.ts";
import { Mailbox } from "./post.ts";

const program = fileURLToPath(new URL("../../target/debug/hallkeep", import.meta.url));
const server = process.env.HALLKEEP_TEST_DATABASE_URL;
if (!server) throw new Error("HALLKEEP_TEST_DATABASE_URL is not set. Run scripts/test-browser.");

/** The addresses whose program a test has stopped. */
const stopped = new Set<string>();

export class Hallkeep {
  private process: ChildProcess | undefined;
  private printed = "";
  private log = "";
  /** The port that the program took, which its log names. */
  private port = 0;
  private stopping = false;
  /** What to do when the program ends by itself, so that nothing goes on waiting for it. */
  onEnd = () => {};

  private constructor(
    private readonly env: NodeJS.ProcessEnv,
    readonly address: string,
    readonly database: postgres.Sql,
    private readonly front: Front,
    readonly mailbox: Mailbox,
  ) {}

  /** `more` is set over what every test has. */
  static async start(more: NodeJS.ProcessEnv = {}): Promise<Hallkeep> {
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
    // The port of an earlier one may be this one's now.
    stopped.delete(address);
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
      // The program that a test has let in says who it is there.
      HALLKEEP_OUTGOING_NETWORKS: "127.0.0.0/8",
      HALLKEEP_PROGRAM_NETWORKS: "127.0.0.0/8",
      ...more,
    };
    const database = postgres(url.href, { max: 1, connection: { search_path: "hallkeep" } });
    const hallkeep = new Hallkeep(env, address, database, front, mailbox);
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
      let serves = false;
      child.stderr.on("data", (text) => {
        log += text;
        this.log += text;
        // The whole line, or the number could be cut short.
        const port = /Hallkeep has started\..* listening=127\.0\.0\.1:(\d+)\n/.exec(log)?.[1];
        if (port === undefined || serves) return;
        serves = true;
        this.port = Number(port);
        started();
      });
      // Once all that it had to say is read.
      child.on("close", (code, signal) => {
        const said = `the program ended (${signal ?? code}):\n${log.slice(-4000)}`;
        if (!serves) failed(new Error(said));
        else if (!this.stopping) {
          this.onEnd();
          // Thrown from here, it is told as what failed the test that runs.
          throw new Error(said);
        }
      });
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

  /** Stops the program where it is, as one that hangs: it takes connections and answers nothing. */
  hang() {
    this.process?.kill("SIGSTOP");
  }

  /** Lets it go on after `hang`, which has to come before `stop`. */
  wake() {
    this.process?.kill("SIGCONT");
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
   * has to be named when there are several. They ask the program itself: while one runs, nothing
   * else here does, so nothing would be passed on. */
  manage(...organization: string[]) {
    const which = organization.flatMap((name) => ["--organization", name]);
    const made = this.run("key", "create", "--owner", "--json", ...which);
    this.env.HALLKEEP_KEY = JSON.parse(made).secret;
    this.env.HALLKEEP_SERVER = `http://127.0.0.1:${this.port}`;
  }

  /** For what is not about approval: a command does at once what would wait for a person. */
  async agentsWaitForNobody() {
    await this.database.unsafe("UPDATE hallkeep.organizations SET agents_need_approval = false");
  }

  /**
   * Puts an account that nobody here is known by where the program keeps one, for the browser that set off last, and
   * gives the id of its page. No server of a test could bring one: the program asks each by https.
   */
  async cameBack(login: string, came: object): Promise<string> {
    const [left] = await this.database`
      SELECT id, login_id, sealed FROM outside_begun WHERE what = 'sign_in' ORDER BY id DESC LIMIT 1`;
    if (left === undefined) throw new Error("nobody set off");
    const { going } = JSON.parse(this.opened(left.login_id, left.id, left.sealed));
    const id = randomUUID();
    const sealed = this.sealed(login, id, JSON.stringify({ ...came, going }));
    await this.database`
      INSERT INTO outside_begun
        (id, what, organization_id, login_id, edition, browser_hash, sealed, expires_at)
      SELECT ${id}, 'unknown', organization_id, login_id, edition, ${Buffer.from(going.browser)},
        ${sealed}, now() + interval '10 minutes'
      FROM outside_editions WHERE login_id = ${login}`;
    return id;
  }

  /** As crates/keys/src/ring.rs seals it: what it is for, which ring key, and AES-256-GCM. */
  private place(login: string, id: string) {
    const [, of, key] =
      /^hk_ring_([0-9a-f]{16})_(\S+)/.exec(this.env.HALLKEEP_KEY_RING ?? "") ?? [];
    if (of === undefined || key === undefined) throw new Error("the key ring reads otherwise");
    const uuid = (text: string) => Buffer.from(text.replaceAll("-", ""), "hex");
    const words = ["hallkeep sealed value", "outside begun"].map((one) => Buffer.from(one));
    const context = Buffer.concat([words[0] as Buffer, uuid(login), uuid(id), words[1] as Buffer]);
    return { of: Buffer.from(of, "hex"), key: Buffer.from(key, "base64url"), context };
  }

  private sealed(login: string, id: string, text: string): Buffer {
    const { of, key, context } = this.place(login, id);
    const nonce = randomBytes(12);
    const seal = createCipheriv("aes-256-gcm", key, nonce).setAAD(context);
    const body = Buffer.concat([seal.update(text, "utf8"), seal.final()]);
    return Buffer.concat([Buffer.from([1]), of, nonce, body, seal.getAuthTag()]);
  }

  private opened(login: string, id: string, sealed: Buffer): string {
    const { key, context } = this.place(login, id);
    const open = createDecipheriv("aes-256-gcm", key, sealed.subarray(9, 21)).setAAD(context);
    open.setAuthTag(sealed.subarray(-16));
    return Buffer.concat([open.update(sealed.subarray(21, -16)), open.final()]).toString("utf8");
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

  /** A test can stop it before the end, which stops it too. */
  async stop() {
    if (this.stopping) return;
    this.stopping = true;
    stopped.add(this.address);
    const child = this.process;
    if (child && child.exitCode === null) {
      child.kill();
      await once(child, "exit");
    }
    this.front.close();
    this.mailbox.close();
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
  private readonly servers: Server[] = [];

  /**
   * `localhost` is 127.0.0.1 and ::1, and a browser asks ::1 first. Both are held: else whoever
   * listens there, or on every address with this port, is asked in place of this.
   */
  static async open(): Promise<Front> {
    for (let tries = 1; ; tries++) {
      const front = new Front();
      await front.hold("127.0.0.1", 0);
      try {
        await front.hold("::1", front.port);
        return front;
      } catch (error) {
        // A machine without IPv6 has nobody there either.
        if ((error as NodeJS.ErrnoException).code !== "EADDRINUSE") return front;
        front.close();
        if (tries === 20) throw error;
      }
    }
  }

  private async hold(host: string, port: number) {
    const server = createServer((from) => this.passOn(from));
    server.listen(port, host);
    await once(server, "listening");
    this.servers.push(server);
  }

  private passOn(from: Socket) {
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
  }

  get port(): number {
    return (this.servers[0]?.address() as AddressInfo).port;
  }

  passTo(port: number) {
    this.to = port;
  }

  close() {
    for (const server of this.servers) server.close();
    for (const one of this.open) one.destroy();
  }
}

interface Fixtures {
  hallkeep: Hallkeep;
  device: Device;
  /** What the browser complained of, such as something the content security policy stopped. */
  complaints: string[];
}

/** Writes down what `page` complains of. */
export function listen(page: Page, complaints: string[]) {
  // Stopping the program cuts what is on its way to a page that is still open, and Firefox complains of a
  // font that it was fetching, with one status or another. Nothing else is let past then: what the last step
  // of a test makes a page do can come as late as that.
  const complain = (said: string) => {
    const cut =
      stopped.has(new URL(page.url()).origin) &&
      said.includes("downloadable font: download failed");
    if (!cut) complaints.push(said);
  };
  page.on("pageerror", (error) => {
    // WebKit tells the page of this, which other browsers keep to themselves: sizes that changed are
    // told of a frame later, and nothing is lost by it.
    if (!error.message.startsWith("ResizeObserver loop completed")) complain(error.message);
  });
  page.on("console", (message) => {
    const said = message.text();
    // An answer that is a refusal is one of these too, and tests ask for some.
    const refusal = said.startsWith("Failed to load resource");
    // Firefox says this of every page whose policy takes no picture, such as the sign-in pages: it
    // asks for a tab's picture by itself.
    const tabPicture = said.includes("/favicon.ico") && said.includes("img-src");
    // And this of a font whose page was left before it came: NS_BINDING_ABORTED.
    const left =
      said.includes("downloadable font: download failed") && said.includes("status=2152398850");
    // To take a picture in WebKit, Playwright adds a style sheet, which the page's policy refuses. A
    // run without pictures still hears of a sheet of the page's own.
    const picture =
      process.env.SHOTS !== undefined && said.startsWith("Refused to apply a stylesheet");
    // A run that keeps a trace, as CI's does, has Playwright put a script of its own into every frame,
    // and Chromium says that the view of a sign-in page does not run it. A script of the view's own would
    // be let through with it, so that it has none is held by `look.rs` of the page and by the journey of
    // the look of both views.
    const traced =
      process.env.CI !== undefined &&
      said ===
        "Blocked script execution in 'about:srcdoc' because the document's frame is sandboxed and the 'allow-scripts' permission is not set.";
    const fault = !refusal && !tabPicture && !left && !picture && !traced;
    if (message.type() === "error" && fault) complain(said);
  });
}

export const test = base.extend<Fixtures>({
  hallkeep: async ({ browser }, use, info) => {
    const hallkeep = await Hallkeep.start();
    // With its pages closed, a test stops waiting for them.
    hallkeep.onEnd = () => {
      for (const context of browser.contexts()) context.close().catch(() => {});
    };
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
      listen(page, complaints);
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
