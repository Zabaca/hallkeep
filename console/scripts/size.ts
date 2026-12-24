// What the whole kit weighs with React, compressed, and that a build holds no page of parts.
// Run after `vite build`.
import { readdirSync, readFileSync } from "node:fs";
import { brotliCompressSync, gzipSync } from "node:zlib";
import { build } from "vite";

const BUDGET = 150 * 1024;

const built = await build({
  logLevel: "error",
  // The server would set this; the build API does not.
  define: { "process.env.NODE_ENV": JSON.stringify("production") },
  build: {
    write: false,
    rollupOptions: { input: "src/parts.ts", preserveEntrySignatures: "exports-only" },
  },
});

const output = (Array.isArray(built) ? built : [built]).flatMap((b) =>
  "output" in b ? b.output : [],
);
const sizes = { js: [0, 0], css: [0, 0], fonts: [0, 0] };
for (const file of output) {
  const body = file.type === "chunk" ? Buffer.from(file.code) : Buffer.from(file.source);
  const kind = file.fileName.endsWith(".js")
    ? sizes.js
    : file.fileName.endsWith(".css")
      ? sizes.css
      : sizes.fonts;
  // A font is compressed already, so it goes over the wire as it is.
  const squeeze = kind !== sizes.fonts;
  kind[0] = (kind[0] ?? 0) + (squeeze ? gzipSync(body, { level: 9 }).length : body.length);
  kind[1] = (kind[1] ?? 0) + (squeeze ? brotliCompressSync(body).length : body.length);
}

const kb = (bytes = 0) => `${(bytes / 1024).toFixed(1)} KB`;
for (const [kind, [gzip, brotli]] of Object.entries(sizes)) {
  console.log(`${kind.padEnd(6)} gzip ${kb(gzip).padStart(9)}   brotli ${kb(brotli).padStart(9)}`);
}
const total = (sizes.js[0] ?? 0) + (sizes.css[0] ?? 0);
console.log(`kit with React, without fonts: ${kb(total)} gzip of ${kb(BUDGET)}`);

const problems: string[] = [];
if (total > BUDGET) problems.push(`the kit is over its budget by ${kb(total - BUDGET)}`);

// A sentence that only the page of parts says.
const shipped = readdirSync("dist/_assets")
  .filter((name) => name.endsWith(".js"))
  .map((name) => readFileSync(`dist/_assets/${name}`, "utf8"))
  .join("");
if (shipped === "") problems.push("dist is empty: run `bun run build` first");
if (shipped.includes("in every state. Made-up names")) {
  problems.push("the page of parts is in the build; it is for development only");
}

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
