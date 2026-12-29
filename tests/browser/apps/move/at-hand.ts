// What `scripts/try-app --move --stop` leaves for whoever goes on by hand: two commands, one file with all that runs,
// and a few lines on what is where. What they have to do is in docs/moving, and is not said here.

import { createHash, X509Certificate } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { app, appUrl, compose, hallkeep, tries } from "../common.ts";
import { authentik, type Somebody, token } from "./authentik.ts";

const project = process.env.COMPOSE_PROJECT_NAME;
const file = `${tries}/compose.yaml`;

const command = (name: string, lines: string[]) =>
  writeFileSync(`${tries}/${name}`, ["#!/usr/bin/env bash", "set -euo pipefail", ...lines, ""].join("\n"), { mode: 0o755 });

/** An app with digits, as a phone has it: by the key, in hexadecimal. */
const digits = (people: Somebody[]) => [
  'case "${1:-}" in',
  ...people.map((who) => `  ${who.login}) key=${who.digits} ;;`),
  `  *) echo "digits ${people.map((who) => who.login).join(" | digits ")}" >&2; exit 1 ;;`,
  "esac",
  'made="$(printf %016x "$(($(date +%s) / 30))" | xxd -r -p | openssl dgst -sha1 -mac HMAC -macopt "hexkey:$key" -r)"',
  'at="$((2 * 0x${made:39:1}))"',
  'printf "%06d\\n" "$(((0x${made:at:8} & 0x7fffffff) % 1000000))"',
];

export function standsAtHand(link: string, people: Somebody[], ofTheApp = ["What it has is in tests/browser/apps/move."]) {
  // With every variable filled in, so that it stands without this run.
  writeFileSync(file, compose("config"), { mode: 0o600 });
  command("digits", digits(people));
  // Beside Hallkeep, with its settings and its key ring, in the folder where it is given.
  command("hallkeep", [
    `mkdir -p "${tries}/home"`,
    "# Its own container names a server for the command, and then no saved profile is looked at.",
    'with=(--env "HALLKEEP_SERVER=${HALLKEEP_SERVER:-}")',
    `for name in $(compgen -e | grep -E '^(HALLKEEP_|AUTHENTIK_|PG)' || true); do with+=(--env "$name"); done`,
    "[ -t 0 ] && [ -t 1 ] || with+=(--no-TTY)",
    `COMPOSE_PROGRESS=quiet exec docker compose --file "${file}" run --rm --no-deps "\${with[@]}" --volume "$PWD:/here" --workdir /here \\`,
    `  --volume "${tries}/home:/home/nonroot" hallkeep "$@"`,
  ]);
  const leaf = new X509Certificate(readFileSync(`${tries}/certs/leaf.crt`));
  const key = createHash("sha256").update(leaf.publicKey.export({ type: "spki", format: "der" })).digest("base64");
  const chrome = [
    `--user-data-dir=${tries}/chrome`,
    "--no-first-run",
    "--no-proxy-server",
    `--host-resolver-rules="MAP *.example.com 127.0.0.1:${process.env.PROXY_PORT}"`,
    `--ignore-certificate-errors-spki-list=${key}`,
  ];
  const said = [
    `Everything of this is thrown away with it. No address here is anybody's, and none is on the internet.`,
    "",
    `  ${app.padEnd(12)} ${appUrl}`,
    `  authentik    ${authentik}, 2026.11`,
    `  Hallkeep     ${hallkeep}, new and empty: ${link}`,
    "",
    "A browser that finds them on this machine, with a profile of its own:",
    `  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" ${chrome.join(" ")} ${appUrl}`,
    "With Playwright: chromium.launchPersistentContext, and the last three as its args.",
    "",
    "Who signs in at authentik:",
    ...people.map((who) => `  ${who.name}: ${who.login}, ${who.email}, password "${who.password}", digits by ${tries}/digits ${who.login}`),
    `  An admin of it: akadmin, password "${token}"`,
    "  Digits count once. For another sign-in wait for the next, up to 30 seconds.",
    "",
    `In ${app}:`,
    ...ofTheApp.map((line) => `  ${line}`),
    "",
    "The command of Hallkeep's. It runs at Hallkeep's own machine, with its settings and its key ring. It reads and writes in the",
    "folder where you are, and is given each variable of yours that begins with HALLKEEP_, AUTHENTIK_ or PG:",
    `  ${tries}/hallkeep`,
    "authentik's database, from there: database.example.com:5432, named authentik. As its admin:",
    `  docker exec --interactive --tty ${project}-authentik-postgres-1 psql --username=authentik`,
    "What all the certificates here are signed by, for whatever asks: /certs/ca.crt, in each container.",
    "",
    `All that runs here, with its settings: ${file}. After a change to it:`,
    `  docker compose --file ${file} up --detach`,
  ];
  writeFileSync(`${tries}/at-hand.txt`, `${said.join("\n")}\n`, { mode: 0o600 });
}
