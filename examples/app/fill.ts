// Puts Notes into a Hallkeep that Northwind Dental has set up, and gives it two customers, the way people
// would: through its pages and its API. What only whoever runs Hallkeep can do is done with its program,
// which needs HALLKEEP_DATABASE_URL.
//
//   bun fill.ts http://localhost:8480 ../../target/debug/hallkeep http://127.0.0.1:4480 notes.env 4481
//
// Writes the settings of Notes into that file, and prints the links with which people get in. The last is the
// port on which Hallkeep's letters are taken meanwhile, and is left out where it has no mail server.

import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { writeFileSync } from "node:fs";
import { Browser, type Json } from "../../scripts/demo-browser.ts";
import { takeLetters } from "./mail.ts";

const [, , issuer = "", program = "", url = "", file = "", mailPort] = process.argv;

const letters = new Map<string, string>();
const mail = mailPort ? await takeLetters(Number(mailPort), ({ to, link }) => link && letters.set(to, link)) : undefined;

/** The link that a letter brings to an address. */
async function letterTo(address: string): Promise<string> {
  for (let tries = 0; tries < 300; tries++) {
    const link = letters.get(address);
    if (link) return link;
    await new Promise((later) => setTimeout(later, 100));
  }
  throw new Error(`no letter came for ${address}`);
}

const hallkeep = (...command: string[]) =>
  execFileSync(program, command, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });

function linkIn(said: string): string {
  const link = /https?:\/\/[^\s"]+\/(recover|invitation)\/[^\s"]+/.exec(said)?.[0];
  if (!link) throw new Error("Hallkeep printed no link");
  return link;
}

const recovery = (organization: string) => linkIn(hallkeep("recover-owner", "--organization", organization));

/** An owner at work in their organization, which they come into by a link. */
class Owner {
  private readonly browser = new Browser(issuer);
  private readonly api: string;

  constructor(organization: string) {
    this.api = `/api/v1/organizations/${organization}`;
  }

  async comeInBy(link: string, fields: Json = {}) {
    await this.browser.joinBy(link, fields);
    return this;
  }

  change(path: string, body: Json, method = "POST") {
    return this.browser.tell(`${this.api}${path}`, body, method);
  }

  async look(path: string): Promise<Json> {
    return JSON.parse(await this.browser.visit(`${this.api}${path}`));
  }
}

// Northwind Dental makes Notes. The app is there once, for all of its customers.
const back = recovery("northwind-dental");
// With the keys of Robin's agents left as they are.
const robin = await new Owner("northwind-dental").comeInBy(back, { old: "keep" });
const app = await robin.change("/apps", {
  name: "notes",
  title: "Notes",
  launch_address: `${url}/`,
  oidc: {
    redirect_addresses: [`${url}/auth/callback`],
    logout_addresses: [`${url}/`],
    tell_sign_out_address: `${url}/auth/backchannel`,
    offline_access: true,
  },
});
await robin.change("/apps/notes/roles", { name: "editor", title: "Editor" });

// Whoever is new can sign up, and starts with an organization of their own. `keeps_apart` is Robin's word that
// Notes keeps its customers apart by `organization`: Hallkeep cannot see it, and refuses without. The terms are
// what they agree to on the way, which is written down: Hallkeep takes an address with https only, so this one is
// made up. Signing up shows that an address is theirs by a letter.
if (mail) {
  await robin.change("/apps/notes/look", { terms_address: "https://example.com/terms" }, "PATCH");
  await robin.change("/apps/notes/sign-up", { own: true, keeps_apart: true });
}

const addressOf = (person: string) => `${person.split(" ")[0]?.toLowerCase()}@example.com`;

/** Makes a customer whose owner writes notes, and invites Ana Duarte into some of its groups. */
async function customer(title: string, runs: string, groupsOfAna: ("staff" | "editors")[]) {
  // The organization is made for Notes, which is open to it from the start and may invite people there.
  const made = await robin.change("/apps/notes/customers", { title, owner: addressOf(runs) });
  const name = made.name as string;
  const link = (made.link as string | null) ?? (await letterTo(addressOf(runs)));
  // Whoever owns it has the app by coming in.
  const owner = await new Owner(name).comeInBy(link, { name: runs });

  // Who else opens it, and who writes in it, is theirs to say. They do it by groups, so that later it is
  // enough to put somebody into one or take them out.
  await owner.change("/groups", { name: "staff", title: "Staff" });
  await owner.change("/groups", { name: "editors", title: "Editors" });
  await owner.change("/access", { app: app.id, group: "staff" });
  await owner.change("/access", { app: app.id, group: "editors", role: "editor" });
  const { items } = (await owner.look("/people")) as { items: { id: string }[] };
  for (const group of ["staff", "editors"]) await owner.change(`/groups/${group}/members`, { person: items[0]?.id });
  const ana = { name: "Ana Duarte", address: addressOf("Ana Duarte"), groups: groupsOfAna, send: false };
  const invited = await owner.change("/invitations", ana);
  const does = groupsOfAna.includes("editors") ? "writes notes" : "reads notes";
  return `${title}\n  Ana Duarte, who ${does}\n    ${invited.link}\n  ${runs}, who runs it and writes notes\n    ${recovery(name)}\n`;
}

const lakeside = await customer("Lakeside Bakery", "June Abara", ["staff", "editors"]);
const harbor = await customer("Harbor Books", "Theo Lind", ["staff"]);

mail?.close();

// Notes' own key. `admin` is the least role that invites people and gives them an app. Because it names Notes, it
// changes nothing but what is of Notes. It still reads what an admin of Northwind Dental reads.
const { secret: key } = await robin.change("/keys", { agent: "notes", role: "admin", apps: ["notes"] });

const { client_id, client_secret } = app.settings as { client_id: string; client_secret: string };
const settings = {
  HALLKEEP_ISSUER: issuer,
  NOTES_URL: url,
  NOTES_CLIENT_ID: client_id,
  NOTES_CLIENT_SECRET: client_secret,
  NOTES_SECRET: randomBytes(32).toString("base64"),
  NOTES_AT_HALLKEEP: `${issuer}/api/v1/organizations/northwind-dental/apps/notes`,
  NOTES_KEY: key as string,
};
const lines = Object.entries(settings).map(([name, value]) => `${name}=${value}\n`);
writeFileSync(file, lines.join(""), { mode: 0o600 });

console.log(`${lakeside}\n${harbor}`);
