// The suite's own interface, as far as run.ts needs it.

const address = `http://127.0.0.1:${process.env.CONFORMANCE_SUITE_PORT ?? 18081}`;

export interface Module {
  testModule: string;
  variant: Record<string, string>;
}

export interface Entry {
  src: string;
  msg: string;
  time: number;
  result?: string;
  /** Set where the suite asks for a picture. */
  upload?: string;
}

export interface Visit {
  url: string;
  method: string;
}

async function ask(method: string, path: string, query: object = {}, body?: string) {
  const url = new URL(path, address);
  url.search = new URLSearchParams(query as Record<string, string>).toString();
  const type = body?.startsWith("data:") ? "text/plain" : "application/json";
  // It answers only what came to its proxy as https.
  const headers = { "x-forwarded-proto": "https", "content-type": type };
  const answer = await fetch(url, { method, headers, body });
  if (!answer.ok) throw new Error(`${method} ${path}: ${answer.status} ${await answer.text()}`);
  const text = await answer.text();
  return text === "" ? undefined : JSON.parse(text);
}

export async function ready(): Promise<void> {
  const until = Date.now() + 3 * 60_000;
  while (true) {
    try {
      await ask("GET", "/api/runner/available");
      return;
    } catch (error) {
      if (Date.now() > until) throw error;
      await Bun.sleep(1000);
    }
  }
}

export async function makePlan(
  planName: string,
  variant: object,
  config: object,
): Promise<{ id: string; modules: Module[] }> {
  const query = { planName, variant: JSON.stringify(variant) };
  return ask("POST", "/api/plan", query, JSON.stringify(config));
}

/** Starts a module, and gives its id. */
export async function begin(plan: string, module: Module): Promise<string> {
  const variant = JSON.stringify(module.variant);
  return (await ask("POST", "/api/runner", { test: module.testModule, plan, variant })).id;
}

export async function state(id: string): Promise<{ status: string; result?: string }> {
  return ask("GET", `/api/info/${id}`);
}

export async function log(id: string): Promise<Entry[]> {
  return ask("GET", `/api/log/${id}`);
}

/** Where the suite wants a browser to go now, and has not been told that one went. */
export async function visits(id: string): Promise<Visit[]> {
  return (await ask("GET", `/api/runner/${id}`)).browser.urlsWithMethod;
}

export async function visited(id: string, { url }: Visit) {
  await ask("POST", `/api/runner/browser/${id}/visit`, { url });
}

export async function showPicture(id: string, upload: string, picture: Buffer) {
  const data = `data:image/png;base64,${picture.toString("base64")}`;
  await ask("POST", `/api/log/${id}/images/${upload}`, {}, data);
}
