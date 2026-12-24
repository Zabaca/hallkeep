// Makes TypeScript types of docs/api/openapi.json, as someone who builds on the API would, and writes
// its examples down as values of them. `scripts/test-api-types` then lets the compiler judge.
// The console is one that builds on it, and has the same types in console/src/api/schema.ts:
// `HALLKEEP_WRITE=1 scripts/test-api-types` writes them, and without that they are compared.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import openapiTS, { astToString } from "openapi-typescript";

type Content = { content?: { "application/json"?: { example?: unknown } } };
type Operation = {
  operationId: string;
  parameters?: { name: string; in: string; example?: unknown }[];
  requestBody?: Content;
  responses: Record<string, Content>;
};

const from = new URL("../../docs/api/openapi.json", import.meta.url);
const described: { paths: Record<string, Record<string, Operation>> } = await Bun.file(from).json();

const lines = ['import type { operations } from "./api";'];
function example(type: string, content: Content | undefined) {
  const value = content?.content?.["application/json"]?.example;
  if (value === undefined) return;
  const whole = `operations${type}["content"]["application/json"]`;
  lines.push(`export const example${lines.length}: ${whole} = ${JSON.stringify(value)};`);
}
for (const operation of Object.values(described.paths).flatMap(Object.values<Operation>)) {
  const of = `["${operation.operationId}"]`;
  example(`${of}["requestBody"]`, operation.requestBody);
  for (const [status, answer] of Object.entries(operation.responses)) {
    if (/^\d+$/.test(status)) example(`${of}["responses"][${status}]`, answer);
  }
  const query = (operation.parameters ?? []).filter((one) => one.in === "query");
  if (query.length > 0) {
    const value = Object.fromEntries(query.map((one) => [one.name, one.example]));
    const type = `operations${of}["parameters"]["query"]`;
    lines.push(`export const example${lines.length}: ${type} = ${JSON.stringify(value)};`);
  }
}
if (lines.length < 40) throw new Error(`only ${lines.length - 1} examples were found`);

const made = new URL("made/", import.meta.url);
mkdirSync(made, { recursive: true });
const types = astToString(await openapiTS(from));
writeFileSync(new URL("api.ts", made), types);
const consoles = new URL("../../console/src/api/schema.ts", import.meta.url);
const whole = `// Made of docs/api/openapi.json by tests/api-types. Not to be changed by hand.\n\n${types}`;
if (process.env["HALLKEEP_WRITE"] === "1") writeFileSync(consoles, whole);
else if (readFileSync(consoles, "utf8") !== whole) {
  throw new Error(
    "console/src/api/schema.ts is not what docs/api/openapi.json says. Run: HALLKEEP_WRITE=1 scripts/test-api-types",
  );
}
writeFileSync(new URL("examples.ts", made), `${lines.join("\n")}\n`);
console.log(`${lines.length - 1} examples`);
