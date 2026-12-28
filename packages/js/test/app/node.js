// The test app on Node: node test/app/node.js, with its settings in APP.

import { createServer } from "node:http";
import { memoryStore } from "../../dist/index.js";
import { send, toRequest } from "../../dist/node.js";
import { notes } from "./app.js";

const settings = JSON.parse(process.env.APP);
const app = notes({ ...settings, store: memoryStore() });

createServer(async (incoming, outgoing) => {
  try {
    await send(await app(toRequest(incoming, settings.url)), outgoing);
  } catch (error) {
    console.error(error);
    outgoing.writeHead(500).end();
  }
}).listen(Number(new URL(settings.url).port), "127.0.0.1", () => console.log("listening"));
