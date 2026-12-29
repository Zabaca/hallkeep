// The README's part on Express, run by Node as it is written there, on both versions that it names. What an
// async function throws ends Node when nothing catches it, so it cannot be tried inside of this process.

import { beforeAll, expect, test } from "bun:test";
import { mkdir } from "node:fs/promises";

const library = `${import.meta.dir}/..`;
const made = `${library}/test/app/made`;
const HERE = "01a2c0bd-0000-7000-8000-00000000000a";

// Somebody at one organization, in place of a Hallkeep.
const AROUND = [
  `import type { Hallkeep, Session } from "@hallkeep/js";
declare const process: { env: Record<string, string> };
const hallkeep = {
  handle: async (request: Request) => (new URL(request.url).pathname === "/auth/me" ? Response.json({ visitor: null }) : null),
  session: async (_request: Request, at: { organization: string }) => {
    if (at.organization !== "${HERE}") throw new HallkeepError("organization", "Another organization.", at);
    return { organization: { id: at.organization, name: "lakeside-bakery", title: "Lakeside Bakery" } } as Session;
  },
  problem: (error: HallkeepError) => error.response(),
} as unknown as Hallkeep;
`,
  `
app.get("/broken", caught(async () => { throw new Error("broken"); }));
const server = app.listen(0, "127.0.0.1", () => console.log((server.address() as { port: number }).port));
`,
];

/** The port that it says it listens on. One that does not start says why. */
async function portOf(node: Bun.Subprocess<"ignore", "pipe", "pipe">): Promise<number> {
  const { value } = await node.stdout.getReader().read();
  const said = new TextDecoder().decode(value).trim();
  if (/^[1-9]\d*$/.test(said)) return Number(said);
  node.kill();
  throw new Error(`The program did not start. It wrote: ${said}${await new Response(node.stderr).text()}`);
}

let program: string;
beforeAll(async () => {
  const readme = await Bun.file(`${library}/README.md`).text();
  const block = [...readme.matchAll(/```ts\n(.*?)```/gs)].map((found) => found[1]!).find((one) => one.includes('from "express"'))!;
  program = block.replace("\n/** Express 4", `\n${AROUND[0]}\n/** Express 4`) + AROUND[1];
  await mkdir(made, { recursive: true });
});

test("it is good TypeScript, as strict as it gets", async () => {
  await Bun.write(`${made}/express.ts`, program);
  const strict = ["--noEmit", "--strict", "--target", "es2023", "--module", "nodenext", "--types", "node", "--skipLibCheck", "--ignoreConfig"];
  const checked = Bun.spawnSync(["bunx", "tsc", ...strict, `${made}/express.ts`], { cwd: library });
  expect(checked.stdout.toString()).toBe("");
}, 30_000);

for (const version of ["express", "express4"]) {
  test(`with ${version}, no address and no error of one person ends it for the others`, async () => {
    const source = new Bun.Transpiler({ loader: "ts" }).transformSync(program);
    await Bun.write(`${made}/${version}.mjs`, source.replace(/from "express"/, `from "${version}"`));
    const node = Bun.spawn(["node", `${made}/${version}.mjs`], { cwd: library, stdout: "pipe", stderr: "pipe" });
    try {
      const port = await portOf(node);
      const ask = async (path: string) => {
        const answer = await fetch(`http://127.0.0.1:${port}${path}`, { signal: AbortSignal.timeout(3000) });
        return [answer.status, answer.headers.get("cache-control"), await answer.text()];
      };
      const ours = [200, "no-store", "Notes of Lakeside Bakery"];
      expect(await ask(`/o/${HERE}/notes`)).toEqual(ours);
      const [status, , said] = await ask("/o/01a2c0bd-0000-7000-8000-00000000000b/notes");
      // The library's own answer, and not that of Express, which has a stack in it.
      expect([status, JSON.parse(String(said)).error]).toEqual([409, "organization"]);
      expect((await ask("/broken"))[0]).toBe(500);
      expect((await ask("/auth/me"))[2]).toBe('{"visitor":null}');
      expect(await ask(`/o/${HERE}/notes`)).toEqual(ours);
      expect(node.exitCode).toBeNull();
    } finally {
      node.kill();
    }
  });
}
