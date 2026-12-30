// Docker for tests with a browser on the same machine.

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";

const addresses = "/proc/net/if_inet6";
const settings = "/proc/sys/net/ipv6/conf";
/** An address that is still being tried out, among the flags of `addresses`. */
const TRIED_OUT = 0x40;

/** The ends of containers on this machine that have no address yet, though they will get one. */
function withoutAddress(): string[] {
  const ready = readFileSync(addresses, "utf8")
    .split("\n")
    .map((line) => line.trim().split(/\s+/))
    .filter(([, , , , flags]) => flags !== undefined && (Number.parseInt(flags, 16) & TRIED_OUT) === 0)
    .map((words) => words[5]);
  const takesNone = (name: string) => {
    try {
      return readFileSync(`${settings}/${name}/disable_ipv6`, "utf8").trim() === "1";
    } catch (thrown) {
      // It can be gone by now, also between a look whether it is there and the reading.
      if ((thrown as NodeJS.ErrnoException).code === "ENOENT") return true;
      throw thrown;
    }
  };
  return readdirSync("/sys/class/net").filter(
    (name) => name.startsWith("veth") && !ready.includes(name) && !takesNone(name),
  );
}

/**
 * Waits after containers were started until the machine's network stays as it is. Linux gives each of them
 * an address about a second after Docker has said that it runs, and Chromium then gives up on every page
 * that is just loading (ERR_NETWORK_CHANGED). Where Docker runs in a machine of its own, as on a Mac, no
 * browser sees any of it.
 */
function networkIsStill(): void {
  if (process.platform !== "linux" || !existsSync(addresses)) return;
  const until = Date.now() + 20_000;
  for (let left = withoutAddress(); left.length > 0; left = withoutAddress()) {
    if (Date.now() > until) throw new Error(`No address after 20 seconds: ${left.join(", ")}`);
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
  }
}

/** `docker compose` in this folder. When it has started something, a browser can be sent there at once. */
export function compose(cwd: string, words: string[], env = process.env): string {
  // The log of an app can be long, and Node stops at 1 MiB.
  const ran = spawnSync("docker", ["compose", ...words], { cwd, env, encoding: "utf8", maxBuffer: 64 << 20 });
  if (ran.error !== undefined) throw ran.error;
  const said = ran.stdout;
  if (ran.status !== 0) {
    // What it said is why it failed. A key can stand in the command and in the answer, and a log is read by all.
    const all = [`docker compose ${words.join(" ")}`, said, ran.stderr].join("\n");
    throw new Error(all.replaceAll(/hk_[a-z]+_[\w-]+/g, "hk_..."));
  }
  if (["up", "start", "restart"].some((word) => words.includes(word))) networkIsStill();
  return said;
}
