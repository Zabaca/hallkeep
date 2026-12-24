// Runs the suite's plans against Hallkeep and holds what it found against expected.json.

import { mkdir, writeFile } from "node:fs/promises";
import type { Page } from "@playwright/test";
import expected from "./expected.json";
import { addApps, go, ISSUER, openBrowser, type Shown, SUITE, setUp } from "./hallkeep.ts";
import * as suite from "./suite.ts";

const PLANS = [
  { name: "oidcc-config-certification-test-plan", variant: {} },
  {
    name: "oidcc-basic-certification-test-plan",
    variant: { server_metadata: "discovery", client_registration: "static_client" },
  },
];
const ALIAS = "hallkeep";
const LONGEST = 3 * 60_000;
const RESULTS = `${import.meta.dir}/results`;

/** Something that the suite did not simply pass, and why that is right. */
interface Expected {
  module: string;
  /** WARNING or FAILURE of a condition, or how the module ended: REVIEW or SKIPPED. */
  result: string;
  condition?: string;
  /** For REVIEW: the heading that the picture has to show, which is what a person would look for. */
  shows?: string;
  why: string;
}

interface Row {
  module: string;
  result: string;
  notes: string[];
  wrong: string[];
}

const unused = new Set<Expected>(expected);

function find(module: string, result: string, condition?: string): Expected | undefined {
  const found = (expected as Expected[]).find(
    (one) => one.module === module && one.result === result && one.condition === condition,
  );
  if (found) unused.delete(found);
  return found;
}

async function run(page: Page, plan: string, module: suite.Module): Promise<Row> {
  const name = module.testModule;
  const row: Row = { module: name, result: "", notes: [], wrong: [] };
  // Each module begins with a browser that nobody has signed in with.
  await page.context().clearCookies();
  const id = await suite.begin(plan, module);
  const until = Date.now() + LONGEST;
  let shown: Shown | undefined;
  let state = await suite.state(id);
  while (!["FINISHED", "INTERRUPTED"].includes(state.status)) {
    if (Date.now() > until) {
      row.wrong.push(`it did not end, and is ${state.status}`);
      break;
    }
    const [visit] = state.status === "WAITING" ? await suite.visits(id) : [];
    if (visit) {
      await suite.visited(id, visit);
      shown = await go(page, visit);
    } else {
      await showPictures(id, shown, row);
      await Bun.sleep(200);
    }
    state = await suite.state(id);
  }
  row.result = state.status === "FINISHED" ? (state.result ?? "") : state.status;
  const log = await suite.log(id);
  await writeFile(`${RESULTS}/${name}.json`, JSON.stringify(log, null, 2));
  judge(row, log);
  return row;
}

/** Gives the suite the picture that it asked for, of what Hallkeep has shown since. */
async function showPictures(id: string, shown: Shown | undefined, row: Row) {
  for (const { upload, time } of await suite.log(id)) {
    if (!upload || !shown || shown.at < time) continue;
    await suite.showPicture(id, upload, shown.picture);
    await writeFile(`${RESULTS}/${row.module}.png`, shown.picture);
    const wanted = find(row.module, "REVIEW")?.shows;
    if (shown.heading === wanted) row.notes.push(`shows "${shown.heading}"`);
    else row.wrong.push(`the picture shows "${shown.heading}" and not "${wanted}"`);
  }
}

function judge(row: Row, log: suite.Entry[]) {
  for (const { src, msg, result = "" } of log) {
    if (!["WARNING", "FAILURE"].includes(result)) continue;
    const found = find(row.module, result, src);
    if (found) row.notes.push(`${result} ${src}: ${found.why}`);
    else row.wrong.push(`${result} ${src}: ${msg}`);
  }
  const ended = ["PASSED", "WARNING", "FAILED"].includes(row.result);
  const found = ended ? undefined : find(row.module, row.result);
  if (found) row.notes.push(found.why);
  else if (!ended) row.wrong.push(`ended as ${row.result}, which is not expected`);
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
  ...addApps(`${SUITE}/test/a/${ALIAS}/callback`),
};

const lines: string[] = [];
let wrong = 0;
for (const { name, variant } of PLANS) {
  const plan = await suite.makePlan(name, variant, config);
  lines.push(`\n**${name}**\n`, "| Module | Result | |", "|---|---|---|");
  for (const module of plan.modules) {
    if (!module.testModule.includes(only)) continue;
    const row = await run(page, plan.id, module);
    wrong += row.wrong.length;
    const said = [...row.wrong.map((one) => `**${one}**`), ...row.notes].join("; ");
    lines.push(`| ${row.module} | ${row.result} | ${said} |`);
    console.log(
      `${row.wrong.length === 0 ? "ok   " : "WRONG"} ${row.module}: ${row.result} ${said}`,
    );
  }
}
await browser.close();

if (only === "") {
  for (const { module, result, condition = "" } of unused) {
    wrong += 1;
    lines.push(`\n**Expected and did not happen:** ${module} ${result} ${condition}`);
  }
}
const table = lines.join("\n");
await writeFile(`${RESULTS}/table.md`, `${table}\n`);
console.log(`${table}\n\n${wrong === 0 ? "Everything is as expected." : `${wrong} not expected.`}`);
process.exit(wrong === 0 ? 0 : 1);
