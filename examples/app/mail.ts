// A mail server for the demo. It takes every letter and sends none: it prints whom each is for, and the link
// or the digits in it. With these anybody comes in as that person, so they are printed here and kept nowhere.
//
//   bun mail.ts 4481

import { once } from "node:events";
import { createServer, type Server, type Socket } from "node:net";

export interface Letter {
  to: string;
  /** The link with which they come in. Undefined when there is none in it. */
  link: string | undefined;
  /** The six digits that somebody types who signs up, to show that the address is theirs. */
  digits: string | undefined;
}

/** No letter of Hallkeep is nearly so long. */
const LONGEST = 1024 * 1024;

/** Only this machine reaches it. */
export async function takeLetters(port: number, take: (letter: Letter) => void): Promise<Server> {
  const server = createServer((socket) => serve(socket, take));
  server.listen(port, "127.0.0.1");
  await once(server, "listening");
  return server;
}

function serve(socket: Socket, take: (letter: Letter) => void) {
  let held = "";
  let to = "";
  let isLetter = false;
  const say = (line: string) => socket.write(`${line}\r\n`);
  socket.on("error", () => socket.destroy());
  say("220 the demo's mail server");
  socket.on("data", (data) => {
    held += data.toString("latin1");
    while (true) {
      const end = isLetter ? "\r\n.\r\n" : "\r\n";
      const at = held.indexOf(end);
      if (at < 0) break;
      const said = held.slice(0, at);
      held = held.slice(at + end.length);
      if (isLetter) {
        isLetter = false;
        take({ to, ...foundIn(said) });
        say("250 taken, and sent to nobody");
      } else if (/^DATA/i.test(said)) {
        isLetter = true;
        say("354 go on");
      } else if (/^QUIT/i.test(said)) {
        say("221 bye");
        socket.end();
      } else {
        // Only what can be seen, since it is printed: a terminal does what some characters say.
        to = /^RCPT TO:<([!-~]+)>/i.exec(said)?.[1] ?? to;
        say("250 yes");
      }
    }
    if (held.length > LONGEST) socket.destroy();
  });
}

function foundIn(letter: string): Omit<Letter, "to"> {
  // A long line is broken in a letter, with `=` at its end, and some characters are written as numbers.
  const text = letter
    .replaceAll("=\r\n", "")
    .replace(/=([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(Number.parseInt(hex, 16)));
  return {
    link: /https?:\/\/[\w.:-]+\/(?:invitation|recover)\/[\w-]+/.exec(text)?.[0],
    digits: /^ *(\d{6})\r?$/m.exec(text)?.[1],
  };
}

if (import.meta.main) {
  await takeLetters(Number(process.argv[2]), ({ to, link, digits }) => console.log(`\nA letter for ${to}\n  ${link ?? digits ?? "It has no link and no digits."}`));
  console.log("Letters are printed here and sent to nobody: this mail server is for the demo only.");
}
