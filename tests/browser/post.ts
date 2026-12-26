// A mail server that keeps what it is sent and delivers nothing.

import { once } from "node:events";
import { type AddressInfo, createServer, type Server } from "node:net";
import { expect } from "@playwright/test";

interface Letter {
  to: string;
  text: string;
}

export class Post {
  readonly letters: Letter[] = [];

  private constructor(private readonly server: Server) {}

  static async open(): Promise<Post> {
    const server = createServer().listen(0, "127.0.0.1");
    await once(server, "listening");
    const post = new Post(server);
    server.on("connection", (socket) => {
      let [unread, to, letter]: [string, string, string[] | undefined] = ["", "", undefined];
      const say = (line: string) => socket.write(`${line}\r\n`);
      say("220 mail.example.com");
      socket.on("error", () => {});
      socket.on("data", (data) => {
        const lines = (unread + data).split("\r\n");
        unread = lines.pop() ?? "";
        for (const line of lines) {
          if (letter && line !== ".") {
            letter.push(line);
          } else if (letter) {
            // Long lines come in pieces, each with this at its end.
            const text = letter.join("\n").replaceAll("=\n", "").replaceAll("=3D", "=");
            post.letters.push({ to, text });
            letter = undefined;
            say("250 taken");
          } else if (line === "DATA") {
            letter = [];
            say("354 go on");
          } else if (line === "QUIT") {
            say("221 bye");
          } else {
            to = line.match(/^RCPT TO:<(.*)>/)?.[1] ?? to;
            say("250 ok");
          }
        }
      });
    });
    return post;
  }

  /** What `hallkeep serve` is told, to send its letters here. */
  get settings() {
    const { port } = this.server.address() as AddressInfo;
    return {
      HALLKEEP_MAIL_HOST: "127.0.0.1",
      HALLKEEP_MAIL_PORT: String(port),
      HALLKEEP_MAIL_SECURITY: "none",
      HALLKEEP_MAIL_SENDER: "login@example.com",
    };
  }

  /** The link in the newest letter to this address. */
  async linkTo(address: string): Promise<string> {
    const newest = () => this.letters.findLast((letter) => letter.to === address);
    await expect.poll(newest, { timeout: 20_000 }).toBeDefined();
    return newest()?.text.match(/https?:\S+\/invitation\/[\w-]+/)?.[0] ?? "";
  }

  close() {
    this.server.close();
  }
}
