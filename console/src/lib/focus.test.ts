import { expect, test } from "bun:test";
import { Glob } from "bun";

test("nothing but moveFocus moves the focus, or somebody who types could be moved", async () => {
  const source = `${import.meta.dir}/..`;
  const found: string[] = [];
  for await (const file of new Glob("**/*.{ts,tsx}").scan(source)) {
    if (file === "lib/focus.ts" || file.endsWith(".test.ts")) continue;
    if (/\bfocus\(/.test(await Bun.file(`${source}/${file}`).text())) found.push(file);
  }
  expect(found).toEqual([]);
});
