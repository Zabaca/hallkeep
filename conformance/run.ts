// Runs the suite's plans against Hallkeep and holds what it found against expected.json.

import { mkdir, writeFile } from "node:fs/promises";
import type { Page } from "@playwright/test";
import expected from "./expected.json";
import {
  addApps,
  go,
  ISSUER,
  openBrowser,
  putProfileInIdToken,
  type Shown,
  SUITE,
  setUp,
  tellSignOut,
} from "./hallkeep.ts";
import { type Expected, judge, type Ran } from "./judge.ts";
import * as suite from "./suite.ts";

const PLANS = [
  { name: "oidcc-config-certification-test-plan", variant: {} },
  {
    name: "oidcc-basic-certification-test-plan",
    variant: { server_metadata: "discovery", client_registration: "static_client" },
  },
  // Once more, with that setting of both apps on.
  {
    name: "oidcc-basic-certification-test-plan",
    called: "oidcc-basic-certification-test-plan, profile_in_id_token",
    variant: { server_metadata: "discovery", client_registration: "static_client" },
    profile: true,
  },
  {
    name: "oidcc-rp-initiated-logout-certification-test-plan",
    variant: { client_registration: "static_client", response_type: "code" },
  },
  {
    name: "oidcc-backchannel-rp-initiated-logout-certification-test-plan",
    variant: { client_registration: "static_client", response_type: "code" },
    told: true,
  },
];
const ALIAS = "hallkeep";
const BASE = `${SUITE}/test/a/${ALIAS}`;
const LONGEST = 3 * 60_000;
const RESULTS = `${import.meta.dir}/results`;

async function run(page: Page, plan: string, module: suite.Module): Promise<Omit<Ran, "plan">> {
  const name = module.testModule;
  const pictures: string[] = [];
  // Each module begins with a browser that nobody has signed in with.
  await page.context().clearCookies();
  const id = await suite.begin(plan, module);
  const until = Date.now() + LONGEST;
  let shown: Shown | undefined;
  let state = await suite.state(id);
  while (!["FINISHED", "INTERRUPTED"].includes(state.status)) {
    if (Date.now() > until) break;
    const [visit] = state.status === "WAITING" ? await suite.visits(id) : [];
    if (visit) {
      await suite.visited(id, visit);
      shown = await go(page, visit);
    } else {
      pictures.push(...(await showPictures(id, shown, name)));
      await Bun.sleep(200);
    }
    state = await suite.state(id);
  }
  const result = state.status === "FINISHED" ? (state.result ?? "") : state.status;
  const log = await suite.log(id);
  await writeFile(`${RESULTS}/${name}-${id}.json`, JSON.stringify(log, null, 2));
  return { module: name, result, log, pictures };
}

/** Gives the suite the picture that it asked for, of what Hallkeep has shown since, and says its
 * heading. */
async function showPictures(id: string, shown: Shown | undefined, module: string) {
  const headings: string[] = [];
  for (const { upload, time } of await suite.log(id)) {
    if (!upload || !shown || shown.at < time) continue;
    await suite.showPicture(id, upload, shown.picture);
    await writeFile(`${RESULTS}/${module}.png`, shown.picture);
    headings.push(shown.heading);
  }
  return headings;
}

const only = process.argv[2] ?? "";
await mkdir(RESULTS, { recursive: true });
await suite.ready();
const browser = await openBrowser();
const page = await browser.newPage();
await setUp(page);
const config = {
  alias: ALIAS,
  description: "Hallkeep",
  server: { discoveryUrl: `${ISSUER}/.well-known/openid-configuration` },
  ...addApps(BASE),
};

const ran: Ran[] = [];
for (const { name, called = name, variant, told, profile } of PLANS) {
  if (profile) putProfileInIdToken(true);
  if (told) tellSignOut(`${BASE}/backchannel_logout`);
  const plan = await suite.makePlan(name, variant, config);
  for (const module of plan.modules) {
    if (!module.testModule.includes(only)) continue;
    const one = await run(page, plan.id, module);
    console.log(`${one.module}: ${one.result}`);
    ran.push({ plan: called, ...one });
  }
  if (profile) putProfileInIdToken(false);
}
await browser.close();

const rows = judge(expected as Expected, ran, only);
const lines = ["| Plan | Module | Result | |", "|---|---|---|---|"];
for (const { plan, module, result, wrong, why } of rows) {
  const said = [...wrong.map((one) => `**${one}**`), why].filter(Boolean).join("; ");
  lines.push(`| ${plan} | ${module} | ${result} | ${said} |`);
}
const wrong = rows.filter((row) => row.wrong.length > 0).length;
// A name that no module has would otherwise find nothing wrong.
const good = wrong === 0 && rows.length > 0;
const end = `${rows.length} modules, ${wrong} of them not as expected.`;
await writeFile(`${RESULTS}/table.md`, `${lines.join("\n")}\n\n${end}\n`);
console.log(`\n${lines.join("\n")}\n\n${end}`);
process.exit(good ? 0 : 1);
