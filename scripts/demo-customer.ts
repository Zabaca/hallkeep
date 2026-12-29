// Opens an app of the running demo to a second organization, for scripts/demo customer: Lakeside Bakery,
// which June Abara owns. Ana Duarte is invited into both, so that one person is at two organizations.
//
//   bun scripts/demo-customer.ts http://localhost:8480 target/debug/hallkeep tasks-dev
//
// What only whoever runs Hallkeep can do is done with its program, which needs HALLKEEP_DATABASE_URL.
// Everything else is done as Robin and June, whose word it needs.

import { execFileSync } from "node:child_process";
import { Browser, type Json } from "./demo-browser.ts";

const [, , issuer = "", program = "", app = ""] = process.argv;
const fail = (why: string): never => {
  console.error(`scripts/demo: ${why}`);
  process.exit(1);
};

/** Runs what prints a link. */
function link(...command: string[]): string {
  const said = execFileSync(program, command, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  return /https?:\/\/[^\s"]+\/(recover|invitation)\/[^\s"]+/.exec(said)?.[0] ?? fail("Hallkeep printed no link.");
}

class Owner {
  readonly browser = new Browser(issuer);

  constructor(private readonly organization: string) {}

  change(path: string, body: Json) {
    return this.browser.tell(`/api/v1/organizations/${this.organization}${path}`, body);
  }

  async look(path: string): Promise<Json & { items: { id: string; name: string }[] }> {
    return JSON.parse(await this.browser.visit(`/api/v1/organizations/${this.organization}${path}`));
  }

  /** Lets Ana in, with the app and these roles in it. A group carries them, since an invitation names groups. */
  async invitesAna(app: unknown, title: unknown, roles: string[]) {
    const group = roles.length > 0 ? "app-writers" : "app-readers";
    await this.change("/groups", { name: group, title: `${title}, ${roles.join(" and ") || "without a role"}` });
    await this.change("/access", { app, group });
    for (const role of roles) await this.change("/access", { app, group, role });
    return (await this.change("/invitations", { name: "Ana Duarte", address: "ana@example.com", groups: [group], send: false })).link;
  }
}

const robin = new Owner("northwind-dental");
await robin.browser.joinBy(link("recover-owner", "--organization", "northwind-dental"), { old: "keep" });
const { id: appId, title } = await robin.look(`/apps/${app}`);
if (!appId) fail(`Northwind Dental has no app "${app}". Add it first, and its roles.`);
const roles = (await robin.look(`/apps/${app}/roles`)).items.map((role) => role.name);

const june = new Owner("lakeside-bakery");
let invitation = "";
try {
  invitation = link("organization", "create", "Lakeside Bakery", "--name", "lakeside-bakery", "--owner", "june@example.com");
} catch {
  fail("Lakeside Bakery is there already, for another app. End this demo with scripts/demo end and start again.");
}
await june.browser.joinBy(invitation, { name: "June Abara" });
const { id } = await june.look("");
const offer = await robin.change(`/apps/${app}/offers`, { to: id });
await june.change(`/offers/${offer.id}/accept`, {});
const person = (await june.look("/people")).items[0]?.id;
await june.change("/access", { app: appId, person });
for (const role of roles) await june.change("/access", { app: appId, person, role });

const atNorthwind = await robin.invitesAna(appId, title, roles);
const atLakeside = await june.invitesAna(appId, title, []);
const has = roles.length > 0 ? `the app as ${roles.join(" and ")}` : "the app, which has no roles";
console.log(`
${title} is open to a second organization now: Lakeside Bakery, with the id ${id}.
Each link lets one person in, once. Open Ana's two in the same browser: it is one Ana, with one passkey.

Ana Duarte at Northwind Dental, with ${has}
  ${atNorthwind}
Ana Duarte at Lakeside Bakery, with the app and no role
  ${atLakeside}
June Abara, who owns Lakeside Bakery, with ${has}
  ${link("recover-owner", "--organization", "lakeside-bakery")}

June's works for an hour. The owner's link of Northwind Dental that was printed before works no more:
scripts/demo link prints another.
`);
