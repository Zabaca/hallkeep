// Asks whether every source of every template is still there. It goes to the network, so it is run by
// hand or weekly (scripts/template-links) and never holds up a pull request. A page that a site hides
// from programs is told apart from one that is gone.
import { templates } from "./check.ts";

const AGENT = "Mozilla/5.0 (compatible; template-link-check)";
/** Answers that say "not for you", and nothing about whether the page is there. */
const HIDDEN = [401, 403, 429];

const wanted = new Map<string, string[]>();
for (const { name, file } of templates()) {
  for (const { url } of file.sources) wanted.set(url, [...(wanted.get(url) ?? []), name]);
}

const ask = async (url: string): Promise<number | string> => {
  let said: number | string = "no answer";
  for (let at = 0; at < 3; at += 1) {
    try {
      const answer = await fetch(url, {
        headers: { "user-agent": AGENT, accept: "text/html,*/*" },
        signal: AbortSignal.timeout(30_000),
      });
      await answer.body?.cancel();
      said = answer.status;
      if (answer.status < 500) return answer.status;
    } catch (error) {
      said = String(error);
    }
    await Bun.sleep(2_000 * (at + 1));
  }
  return said;
};

const urls = [...wanted.keys()];
const dead: string[] = [];
const hidden: string[] = [];
const worker = async () => {
  for (let url = urls.shift(); url !== undefined; url = urls.shift()) {
    const said = await ask(url);
    const line = `${said} ${url} (${wanted.get(url)!.join(", ")})`;
    if (typeof said === "number" && HIDDEN.includes(said)) hidden.push(line);
    else if (typeof said !== "number" || said >= 400) dead.push(line);
  }
};
await Promise.all(Array.from({ length: 6 }, worker));

for (const line of hidden.sort()) console.log(`not told: ${line}`);
for (const line of dead.sort()) console.log(`dead: ${line}`);
console.log(`template links: ${wanted.size} asked, ${dead.length} dead, ${hidden.length} not told`);
process.exit(dead.length > 0 ? 1 : 0);
