// Fills the Hallkeep of scripts/demo the way people would: through its pages and its API, each of them
// in a browser of their own, with a passkey that is made here and forgotten.
//
//   bun scripts/demo-people.ts http://localhost:8480/setup/... target/debug/hallkeep
//
// The program is for the word of whoever runs it that an address is somebody's, which no page takes, and
// needs HALLKEEP_DATABASE_URL. Prints a key for an agent.

import { execFileSync } from "node:child_process";
import { Browser, type Json } from "./demo-browser.ts";

const [, , link = "", program = ""] = process.argv;
const setup = new URL(link);
const here = "/api/v1/organizations/northwind-dental";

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

const robin = new Browser(setup.origin);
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
  const their = new Browser(setup.origin);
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
