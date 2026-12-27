// What somebody who sees nothing is told on a journey walked by keyboard alone, written to
// said/<journey>.txt: each stop of the keyboard, what is spoken up by itself, where the focus is
// after a press, and the whole page at each step.

import { appendFileSync, mkdirSync, rmSync } from "node:fs";
import type { BrowserContext, Page } from "@playwright/test";
import { test } from "../hallkeep.ts";

const begun = new Set<string>();

function file(): string {
  const info = test.info();
  const name = `said/${info.title.replaceAll(" ", "-")}.txt`;
  if (!begun.has(info.testId)) {
    begun.add(info.testId);
    mkdirSync("said", { recursive: true });
    rmSync(name, { force: true });
  }
  return name;
}

/** Writes a line, without the ports and ids that change from run to run. */
export function write(line: string) {
  const steady = line
    .replace(/(localhost|127\.0\.0\.1):\d+/g, "$1:PORT")
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "ID")
    .replace(/\b[0-9A-Z]{4}-[0-9A-Z]{4}\b/g, "NUMBER");
  appendFileSync(file(), `${steady}\n`);
}

/**
 * Listens for what a screen reader speaks up by itself: a change inside a live region that was there
 * before it, and an alert. A region that arrives with its words is often not spoken, and is marked.
 */
export async function listenForSpeech(context: BrowserContext, who: () => string) {
  await context.exposeBinding("hallkeepSaid", (_source, text: string) => {
    write(`  ${who()} hears: ${text}`);
  });
  await context.addInitScript(() => {
    const live = "[role=status], [role=alert], [role=log], [aria-live]:not([aria-live=off])";
    const last = new WeakMap<Element, string>();
    const say = (window as never as { hallkeepSaid: (text: string) => void }).hallkeepSaid;
    const look = (born: Set<Element>) => {
      for (const region of document.querySelectorAll(live)) {
        // Of a log, what was added is spoken, and not all of it again.
        const spoken = region.getAttribute("role") === "log" ? region.lastElementChild : region;
        const text = (spoken?.textContent ?? "").replace(/\s+/g, " ").trim();
        if (text === "" || last.get(region) === text) {
          last.set(region, text);
          continue;
        }
        last.set(region, text);
        const silent = born.has(region) && region.getAttribute("role") !== "alert";
        say(silent ? `(arrived with its region, may be silent) ${text}` : text);
      }
    };
    new MutationObserver((changes) => {
      const born = new Set<Element>();
      for (const change of changes) {
        for (const node of change.addedNodes) {
          if (!(node instanceof Element)) continue;
          if (node.matches(live)) born.add(node);
          for (const inside of node.querySelectorAll(live)) born.add(inside);
        }
      }
      look(born);
    }).observe(document, { childList: true, subtree: true, characterData: true });
  });
}

/** What has the focus, as a screen reader would name it. */
export async function focused(page: Page): Promise<string> {
  const nowhere = await page.evaluate(
    () => document.activeElement === null || document.activeElement === document.body,
  );
  if (nowhere) return "nothing: the top of the page";
  // A press can send the page on just here, and on the next one nothing has the focus. Without a time
  // of its own this would wait for it to the end of the test.
  const thing = page.locator("*:focus").last();
  const [first, ...rest] = (await thing.ariaSnapshot({ timeout: 2_000 })).split("\n");
  return `${first?.replace(/^- /, "") ?? "?"}${rest.length > 0 ? " …" : ""}`;
}
