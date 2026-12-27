// Fills the Hallkeep of scripts/demo the way people would: through its pages and its API, each of them
// in a browser of their own, with a passkey that is made here and forgotten.
//
//   bun scripts/demo-people.ts http://localhost:8480/setup/... target/debug/hallkeep
//
// The program is for the word of whoever runs it that an address is somebody's, which no page takes, and
// needs HALLKEEP_DATABASE_URL. Prints a key for an agent.

import { execFileSync } from "node:child_process";
import { createHash, generateKeyPairSync, randomBytes } from "node:crypto";

const [, , link = "", program = ""] = process.argv;
const setup = new URL(link);
const { origin, hostname } = setup;
const here = "/api/v1/organizations/northwind-dental";

type Json = Record<string, unknown>;

const text = (bytes: Uint8Array) => Buffer.from(bytes).toString("base64url");
const sha256 = (of: string | Uint8Array) => createHash("sha256").update(of).digest();

/** What `navigator.credentials.create` gives, by a device that says nothing of itself. */
function newPasskey(options: Json): Json {
  const id = randomBytes(32);
  const { publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
  const { x = "", y = "" } = publicKey.export({ format: "jwk" });
  // Present, verified, and with a key.
  const flags = 0x01 | 0x04 | 0x40;
  const data = Buffer.concat([
    sha256(hostname),
    Buffer.from([flags, 0, 0, 0, 0]),
    Buffer.alloc(16),
    Buffer.from([0, id.length]),
    id,
    // The key in COSE: a map with its kind, its algorithm, its curve and the two halves of the point.
    Buffer.from([0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32]),
    Buffer.from(x, "base64url"),
    Buffer.from([0x22, 0x58, 32]),
    Buffer.from(y, "base64url"),
  ]);
  // {"fmt": "none", "attStmt": {}, "authData": data} in CBOR.
  const attestation = Buffer.concat([
    Buffer.from([0xa3, 0x63]),
    Buffer.from("fmt"),
    Buffer.from([0x64]),
    Buffer.from("none"),
    Buffer.from([0x67]),
    Buffer.from("attStmt"),
    Buffer.from([0xa0, 0x68]),
    Buffer.from("authData"),
    Buffer.from([0x59, data.length >> 8, data.length & 0xff]),
    data,
  ]);
  const client = { type: "webauthn.create", challenge: options.challenge, origin };
  return {
    id: text(id),
    rawId: text(id),
    type: "public-key",
    response: {
      attestationObject: text(attestation),
      clientDataJSON: text(Buffer.from(JSON.stringify({ ...client, crossOrigin: false }))),
    },
  };
}

/** Somebody's browser: what it needs of one is that it keeps cookies. */
class Browser {
  private readonly cookies = new Map<string, string>();

  private async send(path: string, method = "GET", body?: Json): Promise<Response> {
    const headers = new Headers({ origin, "sec-fetch-site": "same-origin" });
    headers.set("cookie", [...this.cookies].map(([name, value]) => `${name}=${value}`).join("; "));
    if (body) headers.set("content-type", "application/json");
    const answer = await fetch(new URL(path, origin), {
      method,
      headers,
      body: body && JSON.stringify(body),
      redirect: "manual",
    });
    for (const cookie of answer.headers.getSetCookie()) {
      const [, name = "", value = ""] = /^([^=]+)=([^;]*)/.exec(cookie) ?? [];
      if (value) this.cookies.set(name, value);
      else this.cookies.delete(name);
    }
    return answer;
  }

  /** Looks at a page. */
  async visit(path: string): Promise<string> {
    return (await this.send(path)).text();
  }

  /** Sends what the script of a page sends. Anything but a yes is the end of this. */
  async tell(path: string, body: Json, method = "POST"): Promise<Json> {
    const answer = await this.send(path, method, body);
    const said = await answer.text();
    if (!answer.ok) throw new Error(`${method} ${path}: ${answer.status} ${said}`);
    return JSON.parse(said);
  }

  /** Makes a passkey on the page of a link, and is signed in. */
  async joinBy(link: string, fields: Json) {
    const { pathname } = new URL(link);
    const form = /name="form" value="([^"]+)"/.exec(await this.visit(pathname))?.[1];
    if (!form) throw new Error(`${pathname} has no form`);
    const asked = await this.tell(`${pathname}/start`, { form, data: fields });
    const credential = newPasskey(asked.options as Json);
    await this.tell(`${pathname}/finish`, { form, data: { step: asked.step, credential } });
  }

  /** Opens an app, as if they had come from there, up to where they leave Hallkeep. The app itself is
   * nowhere. */
  async open(app: { id: string; back: string }) {
    const asks = new URLSearchParams({
      client_id: app.id,
      redirect_uri: app.back,
      response_type: "code",
      scope: "openid profile email",
      state: text(randomBytes(9)),
      code_challenge: text(sha256(randomBytes(32))),
      code_challenge_method: "S256",
    });
    const onward = (await this.send(`/oauth/authorize?${asks}`)).headers.get("location");
    if (onward?.startsWith(`${origin}/`)) await this.visit(onward);
  }
}

const groups = {
  dentists: "Dentists",
  hygienists: "Hygienists",
  "front-desk": "Front desk",
  office: "Office",
};
const people: [name: string, groups: (keyof typeof groups)[], role?: string][] = [
  ["Amara Osei", ["dentists"]],
  ["Jonas Lind", ["dentists"]],
  ["Mei Tanaka", ["dentists"]],
  ["Luca Moretti", ["hygienists"]],
  ["Noor Haddad", ["hygienists"]],
  ["Elsie Brandt", ["hygienists"]],
  ["Tomas Rivera", ["front-desk"]],
  ["Priya Nair", ["front-desk"]],
  ["Ben Carver", ["front-desk"]],
  ["Hanna Virtanen", ["office", "front-desk"], "helper"],
  ["Kim Aziz", ["office"], "admin"],
];
const apps = {
  handbook: { title: "Handbook", to: ["dentists", "hygienists", "front-desk", "office"] },
  appointments: { title: "Appointments", to: ["dentists", "hygienists", "front-desk"] },
  payroll: { title: "Payroll", to: ["office"] },
};
const addressOf = (name: string) => `${name.split(" ")[0]?.toLowerCase()}@example.com`;

const vouch = (address: string) =>
  execFileSync(program, ["vouch", address, "--yes"], { stdio: ["ignore", "ignore", "inherit"] });

const robin = new Browser();
await robin.joinBy(setup.href, {
  organization: "Northwind Dental",
  name: "Robin Vega",
  address: "robin@example.com",
});
vouch("robin@example.com");
const change = (path: string, body: Json) => robin.tell(`${here}${path}`, body);

for (const [name, title] of Object.entries(groups)) await change("/groups", { name, title });
const all = JSON.parse(await robin.visit(`${here}/people`));
await change("/groups/office/members", { person: all.items[0].id });
const known = new Map<string, { id: string; back: string }>();
for (const [name, { title, to }] of Object.entries(apps)) {
  const back = `https://${name}.example.com/signed-in`;
  const app = {
    name,
    title,
    launch_address: `https://${name}.example.com/`,
    oidc: { redirect_addresses: [back] },
  };
  const made = await change("/apps", app);
  known.set(name, { id: (made.settings as { client_id: string }).client_id, back });
  for (const group of to) await change("/access", { app: name, group });
}

const open = async (who: Browser, name: string, more: { back?: string } = {}) => {
  const app = known.get(name);
  if (app) await who.open({ ...app, ...more });
};
for (const [name, into, role = "member"] of people) {
  const invitation = { address: addressOf(name), name, groups: into, role, send: false };
  const invited = await change("/invitations", invitation);
  const their = new Browser();
  await their.joinBy(invited.link as string, { name });
  vouch(invitation.address);
  await open(their, "handbook");
  if (into.includes("front-desk")) await open(their, "appointments");
  // One who may not, and an app that sends another address than the one it is known by.
  if (name === "Tomas Rivera") await open(their, "payroll");
  const wrong = "https://appointments.example.com/signed-in/";
  if (name === "Priya Nair") await open(their, "appointments", { back: wrong });
}
await open(robin, "payroll");

// The key goes back to Robin, who makes it.
const key = await change("/keys", { agent: "office-helper", role: "admin", expires_in_days: 7 });
console.log(key.secret);
