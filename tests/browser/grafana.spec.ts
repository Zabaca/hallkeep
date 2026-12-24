// The image, compose.yaml and examples/grafana, used as their READMEs say, and a program that others
// wrote: Grafana. scripts/test-containers runs it.

import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, type Page, test } from "@playwright/test";
import { Device, linkIn, setUpAt } from "./device.ts";

const folder = fileURLToPath(new URL("../../examples/grafana", import.meta.url));
const hallkeep = `http://localhost:${process.env.HALLKEEP_PORT ?? 8080}`;
const grafana = `http://localhost:${process.env.GRAFANA_PORT ?? 3000}`;

function run(program: string, ...words: string[]): string {
  return execFileSync(program, words, { cwd: folder, encoding: "utf8" });
}

const compose = (...words: string[]) => run("docker", "compose", ...words);

const down = () => {
  compose("--profile", "grafana", "down", "--volumes", "--rmi", "local");
  rmSync(`${folder}/.env.grafana`, { force: true });
};

// The second start is of what the first test made.
test.describe.configure({ mode: "serial" });

test.beforeAll(() => {
  test.setTimeout(20 * 60_000);
  down();
  compose("up", "--detach", "--build", "--quiet-pull");
});

test.afterAll(({ browserName: _ }, info) => {
  test.setTimeout(2 * 60_000);
  if (info.errors.length > 0) console.log(compose("logs", "--tail", "100", "hallkeep", "grafana"));
  down();
});

/** The command, at the machine itself. */
function command(key: string, ...words: string[]): string {
  return compose("exec", "-T", "-e", `HALLKEEP_KEY=${key}`, "hallkeep", "hallkeep", ...words);
}

async function signInToGrafana(page: Page) {
  // Grafana has its own session, which this ends.
  await page.goto(`${grafana}/logout`);
  await page.goto(`${grafana}/login`);
  await page.getByRole("link", { name: "Sign in with Hallkeep" }).click();
}

/** Who Grafana says it is, and what they may do there. */
async function whoGrafanaSees(page: Page) {
  const inside = (url: URL) => url.origin === grafana && !url.pathname.startsWith("/login");
  await expect(page).toHaveURL(inside);
  const user = await (await page.request.get(`${grafana}/api/user`)).json();
  const [{ role }] = await (await page.request.get(`${grafana}/api/user/orgs`)).json();
  return { name: user.name, by: user.authLabels, role };
}

test("Grafana signs in who Hallkeep lets in, as what Hallkeep says they are", async ({
  page,
  context,
}) => {
  let link = "";
  await expect
    .poll(() => {
      link = compose("logs", "--no-log-prefix", "hallkeep");
      return link;
    })
    .toContain("/setup/");
  await Device.in(context, page);
  await setUpAt(linkIn(link), page);
  // The image has the console in it.
  await page.goto(`${hallkeep}/console`);
  await expect(page).toHaveTitle("Home · Northwind Dental");
  await page.goto(`${hallkeep}/apps`);
  await page.getByRole("button", { name: "Sign out" }).click();

  run("./add-grafana", "robin@example.com");
  const up = () => page.request.get(`${grafana}/api/health`).then((answer) => answer.ok());
  await expect.poll(() => up().catch(() => false), { timeout: 4 * 60_000 }).toBe(true);

  const made = compose(..."exec -T hallkeep hallkeep key create --owner --json".split(" "));
  const key: string = JSON.parse(made).secret;
  const hallkeepRun = (line: string) => command(key, ...line.split(" "));

  // A viewer first: Grafana does not let its last admin become one.
  hallkeepRun("access grant --app grafana --person robin@example.com");
  hallkeepRun("group remove-member grafana-admins --person robin@example.com");
  await signInToGrafana(page);
  await expect(page).toHaveURL(new RegExp(`^${hallkeep}/sign-in\\?request=`));
  await page.getByRole("button", { name: "Use your passkey" }).click();
  const robin = { name: "Robin Vega", by: ["Generic OAuth"] };
  expect(await whoGrafanaSees(page)).toEqual({ ...robin, role: "Viewer" });

  // As ./add-grafana leaves it.
  hallkeepRun("group add-member grafana-admins --person robin@example.com");
  hallkeepRun("access remove --app grafana --person robin@example.com");
  await signInToGrafana(page);
  expect(await whoGrafanaSees(page)).toEqual({ ...robin, role: "Admin" });
  await page.goto(`${grafana}/profile`);
  await expect(page.getByRole("textbox", { name: /^Name/ })).toHaveValue("Robin Vega");

  hallkeepRun("group remove-member grafana-admins --person robin@example.com");
  await signInToGrafana(page);
  await expect(page).toHaveURL(new RegExp(`^${hallkeep}/no-access\\?request=`));
  await expect(page.getByText("Robin Vega").first()).toBeVisible();
  expect((await page.request.get(`${grafana}/api/user`)).status()).toBe(401);

  const log = JSON.parse(hallkeepRun("audit --json"));
  const kinds = log.items.map((entry: { kind: string }) => entry.kind);
  expect(kinds.filter((kind: string) => kind === "app_opened")).toHaveLength(2);
});

test("a second start keeps everything and prints no link", async () => {
  compose("down");
  const from = new Date().toISOString();
  compose("up", "--detach");
  const ready = () => fetch(`${hallkeep}/readyz`).then((answer) => answer.ok);
  await expect.poll(() => ready().catch(() => false), { timeout: 60_000 }).toBe(true);
  const said = compose("logs", "--since", from, "hallkeep");
  expect(said).toContain("Hallkeep has started.");
  expect(said).not.toContain("/setup/");
});

test("the image has no shell, runs as nobody in particular and writes nowhere", () => {
  expect(compose("exec", "-T", "hallkeep", "hallkeep", "--version")).toContain("hallkeep");
  const has = (path: string) => () => compose("exec", "-T", "hallkeep", path, "-c", "true");
  for (const shell of ["sh", "/bin/sh", "/bin/bash", "/busybox/sh"]) expect(has(shell)).toThrow();
  const container = compose("ps", "--quiet", "hallkeep").trim();
  const [{ Config, HostConfig }] = JSON.parse(run("docker", "inspect", container));
  expect(Config.User).toBe("65532:65532");
  expect(HostConfig.ReadonlyRootfs).toBe(true);
});

test("whoever depends on Hallkeep is told when it is ready and when it is not", async () => {
  const container = compose("ps", "--quiet", "hallkeep").trim();
  const health = () => run("docker", "inspect", "--format", "{{.State.Health.Status}}", container);
  await expect.poll(health).toBe("healthy\n");
  const ready = () => compose("exec", "-T", "hallkeep", "hallkeep", "ready");
  expect(ready()).toContain("Hallkeep is ready.");
  compose("stop", "postgres");
  expect(ready).toThrow("[not_ready]");
});
