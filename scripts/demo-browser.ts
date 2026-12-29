// Somebody's browser, for the scripts that fill a demo the way people would: through the pages and the API
// of Hallkeep, with a passkey that is made here and forgotten.

import { createHash, generateKeyPairSync, randomBytes } from "node:crypto";

export type Json = Record<string, unknown>;

const text = (bytes: Uint8Array) => Buffer.from(bytes).toString("base64url");
const sha256 = (of: string | Uint8Array) => createHash("sha256").update(of).digest();

/** What `navigator.credentials.create` gives, by a device that says nothing of itself. */
function newPasskey(options: Json, { origin, hostname }: URL): Json {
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

/** What it needs of a browser is that it keeps cookies. */
export class Browser {
  private readonly cookies = new Map<string, string>();
  private readonly at: URL;

  /** `address` is Hallkeep's, or any in it. */
  constructor(address: string) {
    this.at = new URL(address);
  }

  private async send(path: string, method = "GET", body?: Json): Promise<Response> {
    const headers = new Headers({ origin: this.at.origin, "sec-fetch-site": "same-origin" });
    headers.set("cookie", [...this.cookies].map(([name, value]) => `${name}=${value}`).join("; "));
    if (body) headers.set("content-type", "application/json");
    const answer = await fetch(new URL(path, this.at.origin), {
      method,
      headers,
      body: body ? JSON.stringify(body) : null,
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
    const credential = newPasskey(asked.options as Json, this.at);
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
    if (onward?.startsWith(`${this.at.origin}/`)) await this.visit(onward);
  }
}
