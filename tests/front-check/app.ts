// An app that knows nothing of sign-in. It says exactly what reached it, byte for byte, which no server
// that reads HTTP for us would, and it speaks as a WebSocket when asked to.

import type { Socket } from "bun";
import { createHash } from "node:crypto";

interface Heard {
  text: string;
  open: boolean;
  /** What is still to be sent. */
  rest: Uint8Array;
}

/** A long answer is taken in parts, each when there is room for it. */
function send(socket: Socket<Heard>, bytes: Uint8Array | string = "") {
  const all = Buffer.concat([socket.data.rest, typeof bytes === "string" ? Buffer.from(bytes, "latin1") : bytes]);
  socket.data.rest = all.subarray(Math.max(0, socket.write(all)));
}

function frame(text: string): Uint8Array {
  const bytes = Buffer.from(text, "latin1");
  return Buffer.concat([Buffer.from([0x81, bytes.length]), bytes]);
}

Bun.listen<Heard>({
  hostname: "0.0.0.0",
  port: 3000,
  socket: {
    open(socket) {
      socket.data = { text: "", open: false, rest: new Uint8Array() };
    },
    drain(socket) {
      send(socket);
    },
    data(socket, bytes) {
      const heard = socket.data;
      if (heard.open) {
        send(socket, frame("still here"));
        return;
      }
      heard.text += Buffer.from(bytes).toString("latin1");
      const end = heard.text.indexOf("\r\n\r\n");
      if (end < 0) return;
      const [first = "", ...lines] = heard.text.slice(0, end).split("\r\n");
      const headers = lines.map((line) => {
        const colon = line.indexOf(":");
        return [line.slice(0, colon).toLowerCase(), line.slice(colon + 1).trim()] as const;
      });
      const one = (name: string) => headers.find(([named]) => named === name)?.[1];
      const body = heard.text.slice(end + 4);
      const length = Number(one("content-length") ?? 0);
      const chunked = one("transfer-encoding") !== undefined;
      if (chunked ? !body.endsWith("0\r\n\r\n") : body.length < length) return;
      const [method, target] = first.split(" ");
      heard.text = "";
      if (one("upgrade")?.toLowerCase() === "websocket") {
        heard.open = true;
        const accept = createHash("sha1")
          .update(`${one("sec-websocket-key")}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`)
          .digest("base64");
        send(
          socket,
          `HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: upgrade\r\nx-reached: app\r\nsec-websocket-accept: ${accept}\r\n\r\n`,
        );
        send(socket, frame("hello"));
        return;
      }
      const said = JSON.stringify({ method, target, headers, body });
      const shown = method === "HEAD" ? "" : said;
      send(
        socket,
        `HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nx-reached: app\r\ncontent-length: ${said.length}\r\n\r\n${shown}`,
      );
    },
  },
});
