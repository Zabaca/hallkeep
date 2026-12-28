// The test app on Bun: bun test/app/bun.js, with its settings in APP.

import { memoryStore } from "../../dist/index.js";
import { notes } from "./app.js";

const settings = JSON.parse(process.env.APP);
const app = notes({ ...settings, store: memoryStore() });
const port = Number(new URL(settings.url).port);

Bun.serve({ hostname: "127.0.0.1", port, fetch: app });
console.log("listening");
