// The image, compose.yaml and examples/grafana, used as their READMEs say, and a program that others
// wrote: Grafana. scripts/test-containers runs it, on a copy of those files.

import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, readFileSync, statSync } from "node:fs";
import { connect } from "node:net";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { Device, linkIn, setUpAt } from "./device.ts";
import { compose as composeIn } from "./network.ts";
import { Mailbox } from "./post.ts";

const checkout = process.env.CHECKOUT ?? "";
const example = `${checkout}/examples/grafana`;
const hallkeep = `http://localhost:${process.env.HALLKEEP_PORT}`;
const grafana = `http://localhost:${process.env.GRAFANA_PORT}`;

function run(cwd: string, program: string, words: string[], input?: string | Buffer): string {
  return execFileSync(program, words, { cwd, input, encoding: "utf8" });
}

/** In the folder of the whole project. */
const compose = (...words: string[]) => composeIn(checkout, words);
/** In the folder of the example. */
const composeThere = (...words: string[]) => composeIn(example, words);
const container = () => compose("ps", "--quiet", "hallkeep").trim();
const inspect = (what: string) => run(checkout, "docker", ["inspect", "-f", what, container()]);

// Each goes on with what the one before left, and with the same person at the same device.
test.describe.configure({ mode: "serial" });
let page: Page;

async function aPerson(browser: Browser) {
  const context = await browser.newContext();
  page = await context.newPage();
  await Device.in(context, page);
}

test.beforeAll(async ({ browser }) => {
  test.setTimeout(20 * 60_000);
  await aPerson(browser);
  compose("build");
});

test.afterAll(({ browserName: _ }, info) => {
  if (info.errors.length === 0) return;
  console.log(composeThere("logs", "--tail", "100", "hallkeep", "grafana"));
});

/** The command, at the machine itself. */
function command(key: string, ...words: string[]): string {
  return compose("exec", "-T", "-e", `HALLKEEP_KEY=${key}`, "hallkeep", "hallkeep", ...words);
}

async function signInToGrafana() {
  // Grafana has its own session, which this ends.
  await page.goto(`${grafana}/logout`);
  await page.goto(`${grafana}/login`);
  await page.getByRole("link", { name: "Sign in with Hallkeep" }).click();
}

/** Who Grafana says it is, and what they may do there. */
async function whoGrafanaSees() {
  const inside = (url: URL) => url.origin === grafana && !url.pathname.startsWith("/login");
  await expect(page).toHaveURL(inside);
  const user = await (await page.request.get(`${grafana}/api/user`)).json();
  expect(user.email).toBe("robin@example.com");
  const [{ role }] = await (await page.request.get(`${grafana}/api/user/orgs`)).json();
  return { name: user.name, by: user.authLabels, role };
}

test("the example starts a Hallkeep where there is none, and shows its link", () => {
  composeThere("up", "--detach", "--wait", "--quiet-pull");
  expect(composeThere("logs", "hallkeep")).toContain("/setup/");
  composeThere("down", "--volumes");
});

test("a Hallkeep is started, and set up in its console", async () => {
  compose("up", "--detach");
  let said = "";
  // The steps of a new database alone can take over 20 seconds on a slow machine.
  await expect
    .poll(
      () => {
        said = compose("logs", "--no-log-prefix", "hallkeep");
        return said;
      },
      { timeout: 90_000 },
    )
    .toContain("/setup/");
  await setUpAt(linkIn(said), page);
  // The image has the console in it.
  await page.goto(`${hallkeep}/console`);
  await expect(page).toHaveTitle("Home · Northwind Dental");
  await page.goto(`${hallkeep}/apps`);
  await page.getByRole("button", { name: "Sign out" }).click();
});

test("the example adds Grafana to that Hallkeep once, and never loses its secret", async () => {
  const before = container();
  composeThere("up", "--detach", "--wait");
  expect(container()).toBe(before);

  const file = `${example}/.env.grafana`;
  const add = (person: string) => () => run(example, "./add-grafana", [person]);
  expect(add("robni@example.com")).toThrow("robni@example.com");
  expect(existsSync(file)).toBe(false);

  add("robin@example.com")();
  const written = readFileSync(file, "utf8");
  expect(written).toMatch(/^\w+_CLIENT_ID=\S+\n\w+_CLIENT_SECRET=\S+\n$/);
  expect(statSync(file).mode & 0o777).toBe(0o600);
  expect(container()).toBe(before);

  expect(add("robni@example.com")).toThrow("robni@example.com");
  expect(add("robin@example.com")).toThrow("hallkeep app new-secret grafana");
  expect(readFileSync(file, "utf8")).toBe(written);
  expect(existsSync(`${file}.new`)).toBe(false);
});

test("Grafana signs in who Hallkeep lets in, as what Hallkeep says they are", async () => {
  const up = () => page.request.get(`${grafana}/api/health`).then((answer) => answer.ok());
  await expect.poll(() => up().catch(() => false), { timeout: 4 * 60_000 }).toBe(true);

  const made = compose(..."exec -T hallkeep hallkeep key create --owner --json".split(" "));
  const key: string = JSON.parse(made).secret;
  const hallkeepRun = (line: string) => command(key, ...line.split(" "));

  // A viewer first: Grafana does not let its last admin become one.
  hallkeepRun("access grant --app grafana --person robin@example.com");
  hallkeepRun("group remove-member grafana-admins --person robin@example.com");
  await signInToGrafana();
  await expect(page).toHaveURL(new RegExp(`^${hallkeep}/sign-in\\?request=`));
  await page.getByRole("button", { name: "Use your passkey" }).click();
  const robin = { name: "Robin Vega", by: ["Generic OAuth"] };
  expect(await whoGrafanaSees()).toEqual({ ...robin, role: "Viewer" });

  // As ./add-grafana leaves it.
  hallkeepRun("group add-member grafana-admins --person robin@example.com");
  hallkeepRun("access remove --app grafana --person robin@example.com");
  await signInToGrafana();
  expect(await whoGrafanaSees()).toEqual({ ...robin, role: "Admin" });
  await page.goto(`${grafana}/profile`);
  await expect(page.getByRole("textbox", { name: /^Name/ })).toHaveValue("Robin Vega");

  hallkeepRun("group remove-member grafana-admins --person robin@example.com");
  await signInToGrafana();
  await expect(page).toHaveURL(new RegExp(`^${hallkeep}/no-access\\?request=`));
  await expect(page.getByText("Robin Vega").first()).toBeVisible();
  expect((await page.request.get(`${grafana}/api/user`)).status()).toBe(401);

  // Grafana has the address that ./add-grafana vouched for.
  const vouched = JSON.parse(hallkeepRun("audit --kind address_vouched --json"));
  expect(vouched.items).toHaveLength(1);

  const log = JSON.parse(hallkeepRun("audit --json"));
  const kinds = log.items.map((entry: { kind: string }) => entry.kind);
  expect(kinds.filter((kind: string) => kind === "app_opened")).toHaveLength(2);
});

const inGrafana = (...words: string[]) => composeThere("exec", "-T", "grafana", ...words);

// Each looks for Hallkeep in the same way first, so that it is not a way that finds nothing.
test("Grafana finds Hallkeep and not its database by name", () => {
  const find = (name: string) => () => inGrafana("getent", "hosts", name);
  expect(find("hallkeep")()).toContain("hallkeep");
  expect(find("postgres")).toThrow();
});

test("Grafana does not reach the database by its number either", () => {
  const docker = run(checkout, "docker", ["info", "--format", "{{.OperatingSystem}}"]).trim();
  test.skip(
    docker === "OrbStack",
    "OrbStack lets containers of different networks reach each other",
  );
  const reach = (host: string, port: string) => () => inGrafana("nc", "-z", "-w", "3", host, port);
  expect(reach("hallkeep", "8080")).not.toThrow();
  const postgres = compose("ps", "--quiet", "postgres").trim();
  const numbers = "{{range .NetworkSettings.Networks}}{{.IPAddress}} {{end}}";
  const found = run(checkout, "docker", ["inspect", "-f", numbers, postgres]).trim().split(" ");
  expect(found.length).toBeGreaterThan(0);
  for (const number of found) {
    expect(number).toMatch(/^[\d.]+$/);
    expect(reach(number, "5432")).toThrow();
  }
});

test("a second start keeps everything and prints no link", async () => {
  composeThere("--profile", "grafana", "down");
  const from = new Date().toISOString();
  compose("up", "--detach", "--wait");
  const said = compose("logs", "--since", from, "hallkeep");
  expect(said).toContain("Hallkeep has started.");
  expect(said).not.toContain("/setup/");
});

test("a key ring that was lost is put back from its copy, and people sign in again", async () => {
  const copy = `${checkout}/hallkeep-key-ring`;
  const volume = `${process.env.COMPOSE_PROJECT_NAME}_key-ring`;
  compose("cp", "hallkeep:/var/lib/hallkeep/key-ring", copy);
  expect(statSync(copy).mode & 0o077).toBe(0);

  compose("down");
  run(checkout, "docker", ["volume", "rm", volume]);
  compose("up", "--detach");
  await expect.poll(() => compose("logs", "hallkeep")).toContain("[key_ring_wrong]");

  const put =
    `run --rm -T --no-deps --user 65532 --volume ${volume}:/key-ring --entrypoint sh postgres`.split(
      " ",
    );
  const words = ["compose", ...put, "-c", "cat >/key-ring/key-ring"];
  run(checkout, "docker", words, readFileSync(copy));
  compose("restart", "hallkeep");
  compose("up", "--detach", "--wait");

  await page.context().clearCookies();
  await page.goto(`${hallkeep}/sign-in`);
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await expect(page).toHaveTitle("Home · Northwind Dental");
});

/** As if Grafana had asked Hallkeep longer ago than a token lasts. It keeps that in its database,
 * which has to be at rest for this. */
async function timePasses() {
  const file = `${checkout}/grafana.db`;
  const there = "grafana:/var/lib/grafana/grafana.db";
  // An open page of Grafana's connects again by itself, and would ask before the test does.
  await page.goto("about:blank");
  composeThere("stop", "grafana");
  composeThere("cp", there, file);
  const late = `const { Database } = require("bun:sqlite");
    const { changes } = new Database(process.argv[1]).run(
      "UPDATE user_external_session SET expires_at = datetime('now', '-1 minute')");
    if (changes === 0) throw new Error("Grafana keeps no session");`;
  run(checkout, "bun", ["-e", late, file]);
  // In the container it is root's then, and Grafana is not root.
  chmodSync(file, 0o666);
  composeThere("cp", file, there);
  composeThere("start", "grafana");
  const up = () => page.request.get(`${grafana}/api/health`).then((answer) => answer.ok());
  await expect.poll(() => up().catch(() => false), { timeout: 4 * 60_000 }).toBe(true);
}

test("Grafana asks again, and ends its session with someone's membership", async () => {
  const made = compose(..."exec -T hallkeep hallkeep key create --owner --json".split(" "));
  const hallkeepRun = (line: string) => command(JSON.parse(made).secret, ...line.split(" "));
  hallkeepRun("access grant --app grafana --person robin@example.com");
  hallkeepRun("group add-member grafana-admins --person robin@example.com");
  composeThere("--profile", "grafana", "up", "--detach");
  const up = () => page.request.get(`${grafana}/api/health`).then((answer) => answer.ok());
  await expect.poll(() => up().catch(() => false), { timeout: 4 * 60_000 }).toBe(true);
  await signInToGrafana();
  expect(await whoGrafanaSees()).toMatchObject({ role: "Admin" });

  const inHallkeep = (sql: string) => {
    const psql = "exec -T postgres psql --username=hallkeep --quiet --tuples-only --no-align -c";
    return compose(...psql.split(" "), sql).trim();
  };
  const asked = "SELECT count(*) FROM hallkeep.refresh_tokens WHERE used_at IS NOT NULL";
  const user = () => page.request.get(`${grafana}/api/user`).then((answer) => answer.status());
  expect(inHallkeep(asked)).toBe("0");
  hallkeepRun("group remove-member grafana-admins --person robin@example.com");
  await timePasses();
  expect(await user()).toBe(200);
  expect(inHallkeep(asked)).toBe("1");
  // It takes no notice of the groups then, as README.md there says.
  await page.goto(grafana);
  expect(await whoGrafanaSees()).toMatchObject({ role: "Admin" });

  await timePasses();
  // Robin is the last owner, whose membership nobody can end in any other way.
  inHallkeep("UPDATE hallkeep.memberships SET ended_at = now()");
  expect(await user()).toBe(401);
});

test("the image has no shell, runs as nobody in particular and writes nowhere", () => {
  expect(compose("exec", "-T", "hallkeep", "hallkeep", "--version")).toContain("hallkeep");
  const has = (path: string) => () => compose("exec", "-T", "hallkeep", path, "-c", "true");
  for (const shell of ["sh", "/bin/sh", "/bin/bash", "/busybox/sh"]) expect(has(shell)).toThrow();
  expect(inspect("{{.Config.User}}")).toBe("65532:65532\n");
  expect(inspect("{{.HostConfig.ReadonlyRootfs}}")).toBe("true\n");
});

test("whoever depends on Hallkeep is told when it is ready and when it is not", async () => {
  await expect.poll(() => inspect("{{.State.Health.Status}}")).toBe("healthy\n");
  const ready = () => compose("exec", "-T", "hallkeep", "hallkeep", "ready");
  expect(ready()).toContain("Hallkeep is ready.");
  compose("stop", "postgres");
  expect(ready).toThrow("[not_ready]");
  compose("start", "postgres");
});

test("Hallkeep ends by itself while a request is still being sent", async () => {
  const socket = connect(Number(process.env.HALLKEEP_PORT), "127.0.0.1");
  socket.on("error", () => {});
  await new Promise<void>((sent) => {
    socket.write("GET / HTTP/1.1\r\nhost: localhost\r\n", () => sent());
  });
  const stopped = container();
  const began = Date.now();
  compose("stop", "hallkeep");
  // Longer than Docker waits when nothing else is said, or this shows nothing.
  expect(Date.now() - began).toBeGreaterThan(10_000);
  const code = run(checkout, "docker", ["inspect", "-f", "{{.State.ExitCode}}", stopped]);
  expect(code).toBe("0\n");
  socket.destroy();
});

/** Where a container reaches a program on this machine. Docker on Linux has the machine at the gateway
 * of each network, and in a virtual machine it has a name for it. */
function thisMachine(): { host: string; listen: string } {
  if (process.platform !== "linux") return { host: "host.docker.internal", listen: "127.0.0.1" };
  const network = `${process.env.COMPOSE_PROJECT_NAME}_default`;
  const gateway = "{{range .IPAM.Config}}{{.Gateway}} {{end}}";
  const found = run(checkout, "docker", ["network", "inspect", "-f", gateway, network]);
  const host = found.trim().split(" ")[0] ?? "";
  return { host, listen: host };
}

test("Grafana gets the address that its organization shows, once a code has shown whose it is", async ({
  browser,
}) => {
  test.setTimeout(10 * 60_000);
  const { host, listen } = thisMachine();
  const mailbox = await Mailbox.open(listen);
  process.env.HALLKEEP_MAIL_HOST = host;
  process.env.HALLKEEP_MAIL_PORT = `${mailbox.port}`;
  process.env.HALLKEEP_MAIL_SECURITY = "none";
  process.env.HALLKEEP_MAIL_SENDER = "login@example.com";
  compose("up", "--detach", "--wait", "hallkeep");
  const made = compose(..."exec -T hallkeep hallkeep key create --owner --json".split(" "));
  const hallkeepRun = (line: string) => command(JSON.parse(made).secret, ...line.split(" "));
  // An agent is handed no link of an invitation until a person says yes, which is not what this is about.
  const alone = "UPDATE hallkeep.organizations SET agents_need_approval = false";
  compose(..."exec -T postgres psql --username=hallkeep --quiet -c".split(" "), alone);

  // Kim owns another organization, and has a passkey from there.
  await aPerson(browser);
  await page.goto(linkIn(hallkeepRun("organization create Southwind --owner kim@example.com")));
  await page.getByLabel("Your name").fill("Kim Lund");
  await page.getByRole("button", { name: "Make your passkey" }).click();
  await page.waitForURL("**/console/southwind");

  const work = "kim.lund@example.com";
  await page.goto(linkIn(hallkeepRun(`person invite ${work} --hand-me-the-link`)));
  await page.getByRole("button", { name: "Join as Kim Lund" }).click();
  await page.waitForURL("**/console**");
  await page.goto(`${hallkeep}/ways-in`);
  const shown = page.getByRole("listitem").filter({ hasText: work });
  await shown.getByRole("button", { name: "Send a code to it" }).click();
  await page.getByLabel("The six digits").fill(await mailbox.digits(work));
  await page.getByRole("button", { name: "This address is mine" }).click();
  await expect(shown).toContainText("Yours.");
  hallkeepRun(`access grant --app grafana --person ${work}`);
  await signInToGrafana();
  await expect(page).toHaveURL((url) => url.origin === grafana && url.pathname !== "/login");
  const user = await (await page.request.get(`${grafana}/api/user`)).json();
  expect(user).toMatchObject({ email: work, name: "Kim Lund" });

  // Kim leaves, and the address goes over to somebody new, whom Grafana takes for a second Kim until an
  // admin of Grafana has removed the first, as README.md there says.
  const psql = "exec -T postgres psql --username=hallkeep --quiet -c".split(" ");
  compose(...psql, "UPDATE hallkeep.memberships SET ended_at = now() WHERE name = 'Kim Lund'");
  const comes = async (address: string, name: string, more: string) => {
    hallkeepRun(`person invite ${address}${more}`);
    await aPerson(browser);
    await page.goto(`${await mailbox.invitation(address)}?new`);
    await page.getByLabel("Your name").fill(name);
    await page.getByRole("button", { name: "Make your passkey" }).click();
    await page.waitForURL("**/apps");
    await signInToGrafana();
  };
  await comes("sam@example.com", "Sam Ito", " --group grafana-admins");
  const signedIn = (url: URL) => url.origin === grafana && url.pathname !== "/login";
  await expect(page).toHaveURL(signedIn);
  const admin = page;
  await comes(work, "Lee Park", "");
  hallkeepRun(`access grant --app grafana --person ${work}`);
  await signInToGrafana();
  await expect(page.getByText("User sync failed")).toBeVisible();
  const removed = await admin.request.delete(`${grafana}/api/org/users/${user.id}`);
  expect(removed.ok(), await removed.text()).toBe(true);
  await signInToGrafana();
  await expect(page).toHaveURL(signedIn);
  mailbox.close();
});
