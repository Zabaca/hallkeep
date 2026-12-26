// What a person has beside their browser: a mailbox, and a phone with an authenticator app.

import { createHmac } from "node:crypto";
import { once } from "node:events";
import { createServer, type Server, type Socket } from "node:net";
import { expect } from "@playwright/test";

interface Letter {
  to: string;
  text: string;
}

/** A mail server that keeps what it is given. */
export class Mailbox {
  private readonly letters: Letter[] = [];

  private constructor(
    private readonly server: Server,
    readonly port: number,
  ) {}

  static async open(): Promise<Mailbox> {
    const server = createServer();
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const address = server.address();
    if (address === null || typeof address === "string") throw new Error("no port");
    const mailbox = new Mailbox(server, address.port);
    server.on("connection", (socket) => mailbox.serve(socket));
    return mailbox;
  }

  private serve(socket: Socket) {
    let held = "";
    let to = "";
    let isLetter = false;
    const say = (line: string) => socket.write(`${line}\r\n`);
    // Whoever hangs up in the middle has told us nothing.
    socket.on("error", () => socket.destroy());
    say("220 mail.example.com");
    socket.on("data", (data) => {
      held += data.toString("latin1");
      while (true) {
        const end = isLetter ? "\r\n.\r\n" : "\r\n";
        const at = held.indexOf(end);
        if (at < 0) return;
        const said = held.slice(0, at);
        held = held.slice(at + end.length);
        if (isLetter) {
          this.letters.push({ to, text: plain(said) });
          isLetter = false;
          say("250 kept");
        } else if (/^DATA/i.test(said)) {
          isLetter = true;
          say("354 go on");
        } else if (/^QUIT/i.test(said)) {
          say("221 bye");
          socket.end();
        } else {
          to = said.match(/^RCPT TO:<(.*?)>/i)?.[1] ?? to;
          say("250 yes");
        }
      }
    });
  }

  /** The newest letter to this address, once there are so many. */
  async letter(to: string, count = 1): Promise<string> {
    const theirs = () => this.letters.filter((letter) => letter.to === to);
    await expect.poll(() => theirs().length, { timeout: 15_000 }).toBeGreaterThanOrEqual(count);
    return theirs()[count - 1]?.text ?? "";
  }

  async digits(to: string, count = 1): Promise<string> {
    const letter = await this.letter(to, count);
    const digits = letter.match(/^\s*(\d{6})\s*$/m)?.[1];
    if (!digits) throw new Error(`no digits in ${letter}`);
    return digits;
  }

  async link(to: string, count = 1): Promise<string> {
    const letter = await this.letter(to, count);
    const link = letter.match(/https?:\/\/\S+\/recover\/[\w-]+/)?.[0];
    if (!link) throw new Error(`no link in ${letter}`);
    return link;
  }

  close() {
    this.server.close();
  }
}

/** Undoes quoted-printable. */
function plain(letter: string): string {
  const bytes = letter
    .replaceAll("=\r\n", "")
    .replace(/=([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(Number.parseInt(hex, 16)));
  return Buffer.from(bytes, "latin1").toString("utf8");
}

/** The six digits that an app shows for a key as the page writes it, so many half minutes from now. */
export function digitsOf(key: string, later = 0): string {
  const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  const bits = [...key.replaceAll(" ", "")]
    .map((letter) => letters.indexOf(letter).toString(2).padStart(5, "0"))
    .join("");
  const bytes = bits.match(/.{8}/g)?.map((byte) => Number.parseInt(byte, 2)) ?? [];
  const count = Buffer.alloc(8);
  count.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000) + later));
  const sum = createHmac("sha1", Buffer.from(bytes)).update(count).digest();
  const from = (sum.at(-1) ?? 0) & 15;
  const number = (sum.readUInt32BE(from) & 0x7fffffff) % 1_000_000;
  return String(number).padStart(6, "0");
}
