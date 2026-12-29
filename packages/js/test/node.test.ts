// The request of node:http as the library reads it, beside a parser of the app's own.

import { expect, test } from "bun:test";
import { createServer, type IncomingMessage } from "node:http";
import type { AddressInfo } from "node:net";
import { toRequest } from "../src/node.ts";
import { APP } from "./fake.ts";

/** Reads a body as the parsers of frameworks do: from the request of node:http itself. */
async function parsed(incoming: IncomingMessage): Promise<string> {
  let body = "";
  for await (const part of incoming) body += part;
  return body;
}

async function sent(body: string, answer: (incoming: IncomingMessage) => Promise<string>): Promise<string> {
  const server = createServer((incoming, outgoing) => void answer(incoming).then((text) => outgoing.end(text)));
  await new Promise<void>((listens) => server.listen(0, "127.0.0.1", listens));
  try {
    const { port } = server.address() as AddressInfo;
    return await (await fetch(`http://127.0.0.1:${port}/notes`, { method: "POST", body, signal: AbortSignal.timeout(3000) })).text();
  } finally {
    server.closeAllConnections();
    server.close();
  }
}

for (const body of ["text=Order+flour", "x".repeat(300_000)]) {
  test(`a body of ${body.length} bytes is whole for whoever reads it`, async () => {
    // An app's parser that runs after the library has seen the request, and some time later.
    const after = await sent(body, async (incoming) => {
      toRequest(incoming, APP);
      await Bun.sleep(20);
      return parsed(incoming);
    });
    expect(after === body).toBe(true);
    // One that ran before: the request can still be asked about, by its headers.
    const before = await sent(body, async (incoming) => {
      const read = await parsed(incoming);
      return `${toRequest(incoming, APP).method} ${read.length}`;
    });
    expect(before).toBe(`POST ${body.length}`);
    // The library itself, as for a sign-out that Hallkeep tells of.
    expect((await sent(body, (incoming) => toRequest(incoming, APP).text())) === body).toBe(true);
  });
}
