// An app that signs people in by SAML, and then leads them on to another host, as many do.

import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { deflateRawSync } from "node:zlib";
import type { Hallkeep } from "./hallkeep.ts";

export class SamlApp {
  /** How many answers came to it. */
  answers = 0;
  /** The last of them, as it was signed. */
  last = "";
  /** Whether it sends its request as a form of its own page, in place of by redirect. */
  posts = false;
  /** Where it wants the answer, when it says so. */
  wants: string | undefined;
  private signIn = "";

  private constructor(
    /** What people open. It has another host than where the app leads them in the end. */
    readonly address: string,
    private readonly servers: Server[],
  ) {}

  /** Adds an app that calls people by their address. Nobody has access yet. */
  static async add(hallkeep: Hallkeep): Promise<SamlApp> {
    const inside = createServer((_, response) => {
      response.writeHead(200, { "content-type": "text/plain" });
      response.end("Hello Robin Vega, on the first page.");
    });
    const door = createServer();
    const ports: number[] = [];
    for (const server of [door, inside]) {
      server.listen(0, "127.0.0.1");
      await once(server, "listening");
      ports.push((server.address() as AddressInfo).port);
    }
    const app = new SamlApp(`http://127.0.0.1:${ports[0]}`, [door, inside]);
    hallkeep.manage();
    const added = hallkeep.run(
      ...["saml", "add", "wiki", "--title", "Wiki", "--json"],
      ...["--id", `${app.address}/metadata`, "--address", `${app.address}/acs`],
    );
    app.signIn = `${hallkeep.address}${new URL(JSON.parse(added).saml_settings.sign_in_address).pathname}`;
    door.on("request", async (request, response) => {
      if (request.url !== "/acs") return app.begin(response);
      let sent = "";
      for await (const part of request) sent += part;
      const form = new URLSearchParams(sent);
      const said = Buffer.from(form.get("SAMLResponse") ?? "", "base64").toString();
      app.answers += 1;
      app.last = said;
      const good = said.includes(">robin@example.com</") && form.get("RelayState") === STATE;
      if (!good) return response.writeHead(400, { "content-type": "text/plain" }).end("No.");
      // On to another host, once more by way of its own.
      response.writeHead(303, { location: `http://localhost:${ports[1]}/` }).end();
    });
    return app;
  }

  private begin(response: import("node:http").ServerResponse) {
    const wants = this.wants === undefined ? "" : ` AssertionConsumerServiceURL="${this.wants}"`;
    const request = `<p:AuthnRequest xmlns:p="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:a="urn:oasis:names:tc:SAML:2.0:assertion" ID="_${randomBytes(16).toString("hex")}" Version="2.0" IssueInstant="${new Date().toISOString()}" Destination="${this.signIn}"${wants}><a:Issuer>${this.address}/metadata</a:Issuer></p:AuthnRequest>`;
    if (this.posts) {
      const sent = Buffer.from(request).toString("base64");
      response.writeHead(200, { "content-type": "text/html" });
      response.end(`<!doctype html><title>Wiki</title>
        <form method="post" action="${this.signIn}">
        <input type="hidden" name="SAMLRequest" value="${sent}">
        <input type="hidden" name="RelayState" value="${STATE.replaceAll('"', "&quot;")}">
        <button>Sign in</button></form>`);
      return;
    }
    const sent = new URLSearchParams({
      SAMLRequest: deflateRawSync(request).toString("base64"),
      RelayState: STATE,
    });
    response.writeHead(302, { location: `${this.signIn}?${sent}` }).end();
  }

  stop() {
    for (const server of this.servers) {
      server.close();
      server.closeAllConnections();
    }
  }
}

const STATE = 'page "one" <&>';
