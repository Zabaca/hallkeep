// Runs worker.js, as bundled into made/, in workerd by way of Miniflare: node test/app/workers.js,
// with the app's settings in APP.

import { fileURLToPath } from "node:url";
import { convertV4MiniflareOptions, Miniflare } from "miniflare";

const settings = JSON.parse(process.env.APP);

const runtime = new Miniflare(convertV4MiniflareOptions({
  host: "127.0.0.1",
  port: Number(new URL(settings.url).port),
  modules: true,
  scriptPath: fileURLToPath(new URL("made/worker.js", import.meta.url)),
  compatibilityDate: "2026-12-01",
  bindings: { APP: process.env.APP },
  durableObjects: { STORE: { className: "HallkeepStore", useSQLite: true } },
  modulesRoot: fileURLToPath(new URL("made", import.meta.url)),
}));
await runtime.ready;
console.log("listening");

process.on("SIGTERM", () => runtime.dispose().then(() => process.exit(0)));
