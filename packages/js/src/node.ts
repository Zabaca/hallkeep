// For node:http, and what is built on it: its request and answer in the form that the library takes.

import type { IncomingMessage, ServerResponse } from "node:http";
import { Readable } from "node:stream";

/** What a Request of the web may not be, and node:http takes. */
const FORBIDDEN = new Set(["CONNECT", "TRACE", "TRACK"]);

/** The path and query that were asked for. A proxy is asked with a whole address, and `*` names no
 * page. */
function asked(target: string): string {
  if (target.startsWith("/")) return target;
  if (!URL.canParse(target)) return "/";
  const { pathname, search } = new URL(target);
  return pathname.startsWith("/") ? `${pathname}${search}` : "/";
}

/**
 * The request as the library reads it. The address is the app's own `url`, and not what the request
 * says of itself. Read the body nowhere before this: Hallkeep tells of a sign-out in one.
 */
export function toRequest(incoming: IncomingMessage, url: string): Request {
  const headers = new Headers();
  for (const [name, value] of Object.entries(incoming.headers)) {
    if (name.startsWith(":")) continue;
    for (const one of Array.isArray(value) ? value : [value ?? ""]) headers.append(name, one);
  }
  const sent = incoming.method ?? "GET";
  // Under another name, which nothing answers to, rather than an error that would end Node.
  const method = FORBIDDEN.has(sent.toUpperCase()) ? `X-${sent}` : sent;
  const hasBody = method !== "GET" && method !== "HEAD";
  // Joined as text: a path such as //other.example.com would else name another host.
  return new Request(`${new URL(url).origin}${asked(incoming.url ?? "/")}`, {
    method,
    headers,
    ...(hasBody ? { body: Readable.toWeb(incoming) as unknown as ReadableStream, duplex: "half" } : {}),
  } as RequestInit);
}

/** Sends the library's answer, with each of its cookies. */
export async function send(response: Response, outgoing: ServerResponse): Promise<void> {
  for (const [name, value] of response.headers) {
    if (name !== "set-cookie") outgoing.setHeader(name, value);
  }
  const cookies = response.headers.getSetCookie();
  if (cookies.length > 0) outgoing.setHeader("set-cookie", cookies);
  outgoing.writeHead(response.status);
  outgoing.end(Buffer.from(await response.arrayBuffer()));
}
