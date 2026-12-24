// How long compose.yaml takes to print its link, and what Hallkeep holds in memory before and after
// people sign in to an app. scripts/measure runs it, which builds the image first.

import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";
import { App } from "./app.ts";
import { Device, linkIn, setUpAt } from "./device.ts";
import type { Hallkeep } from "./hallkeep.ts";

const times = Number(process.argv[2] ?? 1000);
const folder = fileURLToPath(new URL("../..", import.meta.url));

function docker(...words: string[]): string {
  return execFileSync("docker", words, { cwd: folder, encoding: "utf8" });
}

const compose = (...words: string[]) => docker("compose", ...words);

/** Resident memory in MB, all of it and the part that is not the program's own file. The image has
 * nothing to look with, so another container looks at its processes. */
function memory(): string {
  const container = compose("ps", "--quiet", "hallkeep").trim();
  const postgres = compose("config", "--images", "postgres").trim();
  const beside = [
    "run",
    "--rm",
    "--pid",
    `container:${container}`,
    "--entrypoint",
    "cat",
    postgres,
  ];
  const status = docker(...beside, "/proc/1/status");
  const megabytes = (name: string) =>
    (Number(status.match(new RegExp(`${name}:\\s+(\\d+) kB`))?.[1]) / 1024).toFixed(1);
  return `${megabytes("VmRSS")} MB (${megabytes("RssAnon")} its own)`;
}

compose("down", "--volumes");
const from = performance.now();
compose("up", "--detach");
let said = "";
while (!said.includes("/setup/")) said = compose("logs", "--no-log-prefix", "hallkeep");
const link = Math.round(performance.now() - from);
await new Promise((done) => setTimeout(done, 10_000));
const idle = memory();

const browser = await chromium.launch();
const context = await browser.newContext();
const page = await context.newPage();
await Device.in(context, page);
await setUpAt(linkIn(said), page);

const key: string[] = [];
const run = (...words: string[]) => compose("exec", "-T", ...key, "hallkeep", "hallkeep", ...words);
const { secret } = JSON.parse(run("key", "create", "--owner", "--json"));
key.push("-e", `HALLKEEP_KEY=${secret}`);
const app = await App.add({ run } as unknown as Hallkeep, "wiki");
run("access", "grant", "--app", "wiki", "--person", "robin@example.com");

const began = performance.now();
for (let done = 0; done < times; done += 1) {
  await context.clearCookies();
  await page.goto(app.address);
  await page.getByRole("button", { name: "Use your passkey" }).click();
  await page.waitForURL(`${app.address}/callback?**`);
  const answer = await page.locator("body").innerText();
  if (answer !== "Hello Robin Vega, on the first page.") throw new Error(answer);
}
const each = Math.round((performance.now() - began) / times);
const after = memory();
await new Promise((done) => setTimeout(done, 30_000));

console.log(
  `link after ${link} ms, idle ${idle}, after ${times} sign-ins ${after}, half a minute later ${memory()}, ${each} ms for each sign-in with its browser`,
);
app.stop();
await browser.close();
compose("down", "--volumes");
