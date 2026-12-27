// A walk past every page about passwords, codes, second steps and getting back in. What is done at each
// is for whoever walks: one looks for what a person would run into, the other takes a picture.

import type { Page } from "@playwright/test";
import { linkIn } from "./device.ts";
import type { Hallkeep } from "./hallkeep.ts";
import { digitsOf } from "./post.ts";

const ROBIN = "robin@example.com";
const PASSWORD = "seven green boats";

/** Starts at an installation that is set up, on a page that is signed in. Ends signed out. */
export async function tour(
  hallkeep: Hallkeep,
  page: Page,
  at: (name: string) => Promise<void>,
  { script = true } = {},
) {
  const open = (path: string) => page.goto(`${hallkeep.address}${path}`);
  const press = (name: string) => page.getByRole("button", { name }).click();
  const code = page.getByLabel(/^The six digits/);
  // Agents whose keys go back to them.
  const agents = async (...names: string[]) => {
    const db = hallkeep.database;
    for (const name of names) {
      const id = crypto.randomUUID();
      await db`INSERT INTO agents (organization_id, id, name, role_id)
        SELECT organization_id, ${id}, ${name}, id FROM roles WHERE key = 'member' AND app_id IS NULL`;
      await db`INSERT INTO keys (organization_id, id, agent_id, hash, expires_at, made_by_membership)
        SELECT organization_id, gen_random_uuid(), ${id}, sha256(${name}::text::bytea),
          now() + interval '1 day', id FROM memberships`;
    }
  };

  await open("/ways-in");
  await at("ways-in");
  await press("Send a code to it");
  await at("address-code");
  await code.fill(await hallkeep.mailbox.digits(ROBIN));
  await press("This address is mine");

  await open("/ways-in/password");
  await at("set-password");
  await page.getByLabel("Your new password").fill("password1234");
  await press("Set it");
  await at("set-password-mistake");
  await page.getByLabel("Your new password").fill(PASSWORD);
  await press("Set it");

  await open("/ways-in/second-step");
  await at("set-second-step");
  await page.getByText("I cannot use the picture").click();
  const key = await page.locator("code.secret").innerText();
  await code.fill("000000");
  await press("Turn it on");
  await at("set-second-step-mistake");
  await code.fill(digitsOf(key));
  await press("Turn it on");
  await page.locator(".codes").waitFor();
  await at("recovery-codes");
  await page.reload();
  await at("recovery-codes-again");
  await page.getByRole("link", { name: "I have written them down" }).click();
  for (const part of await page.locator("summary").all()) await part.click();
  await at("ways-in-all");

  await open("/apps");
  await press("Sign out");
  await open("/sign-in/password");
  await at("password");
  await page.getByLabel("Your email address").fill(ROBIN);
  await page.getByLabel("Your password").fill("not my password");
  await press("Sign in");
  await at("password-mistake");
  await page.getByLabel("Your password").fill(PASSWORD);
  await press("Sign in");
  await page.getByText("I do not have my phone").click();
  await at("second-step");
  await code.fill("000000");
  await press("Go on");
  await at("second-step-mistake");

  await open("/sign-in/code");
  await at("ask-code");
  await page.getByLabel("Your email address").fill(ROBIN);
  await press("Send me a code");
  await code.fill("000000");
  await press("Sign in");
  await at("code-mistake");

  await open("/recover");
  await page.getByText("I am an owner").click();
  await at("ask-recovery");
  await page.getByLabel("Your email address").fill(ROBIN);
  await press("Send me a link");
  await page.getByText("No letter came").click();
  await at("recovery-asked");
  const link = await hallkeep.mailbox.link(ROBIN);
  await page.goto(link);
  await at("recover-second-step");
  await code.fill(digitsOf(key, 1));
  await agents("backup", "deploy");
  await press("Go on");
  await at("recover");
  // A passkey takes the script.
  if (script) {
    await press("Make your passkey");
    await page.getByText("Choose one of the two.").waitFor();
    await at("recover-mistake");
  }
  await page.getByRole("radio", { name: /^Keep it/ }).check();
  await at("recover-chosen");
  await agents("invoices", "reports", "search-index", "a-name-as-long-as-one-can-be-for-an-agent-that-works-at-night");
  await page.getByRole("link", { name: "Set a password instead" }).click();
  await page.getByText("6 keys for agents were made in your name").click();
  await at("recover-password");
  await page.getByLabel("Your new password").fill("eight red kites here");
  await page.getByRole("radio", { name: /^Remove it/ }).check();
  await press("Set it and sign in");
  await open("/apps");
  await at("came-back");
  await page.goto(link);
  await at("recover-over");
  // Two organizations that do not take the same.
  const db = hallkeep.database;
  const vet = crypto.randomUUID();
  await db`INSERT INTO organizations (id, name, title, rules) VALUES (${vet}, 'lakeside-vet',
    'Lakeside Vet', '{"methods": ["passkey"], "second_step": false}')`;
  await db`INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
    SELECT gen_random_uuid(), ${vet}, person_id, name, 'robin.vega@vet.example.com', true FROM memberships`;
  await open("/ways-in");
  for (const part of await page.locator("summary").all()) await part.click();
  await at("ways-in-two-places");
  // Invited to a third at another address, and then somebody new to the first.
  const made = hallkeep.run("organization", "create", "Harbor Books", "--owner", "books@example.com");
  await db`UPDATE organizations SET rules = jsonb_set(rules, '{methods}', '["passkey", "password"]')`;
  await db`INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name,
      created_at, last_used_at)
    SELECT gen_random_uuid(), p.id, i.passkey_domain, 'another', '{}', 'Office laptop',
      now() - interval '40 days', now() - interval '3 days' FROM people p, issuers i`;
  await page.goto(linkIn(made));
  await at("join");
  await page.getByRole("checkbox").first().check();
  await at("join-ticked");
  await press("Join as Robin Vega");
  await page.getByRole("heading", { name: "This stops working" }).waitFor();
  await at("join-stops");
  await db`DELETE FROM passkeys`;
  await page.goto(linkIn(made));
  await press("Join as Robin Vega");
  await page.getByText("You need a passkey").waitFor();
  await at("join-stops-all");
  await open("/apps");
  await press("Sign out");
  hallkeep.manage("northwind-dental");
  hallkeep.run("person", "invite", "sam@example.com");
  await page.goto(await hallkeep.mailbox.invitation("sam@example.com"));
  await at("invitation");
  await page.getByRole("link", { name: "Set a password instead" }).click();
  await at("join-password");
  await page.getByLabel("Your name").fill("Sam Ito");
  await page.getByLabel("Your new password").fill("sam@example.com");
  await press("Join and sign in");
  await at("join-password-mistake");
  // A link that was passed on does less.
  await db`UPDATE organizations SET rules = '{"methods": ["password"]}' WHERE name = 'northwind-dental'`;
  await hallkeep.agentsWaitForNobody();
  const handed = ["person", "invite", "kim@example.com", "--hand-me-the-link"];
  await page.goto(linkIn(hallkeep.run(...handed)));
  await at("invitation-by-hand");
  // An owner whom only a code by mail would let in, and who gets none.
  await db`UPDATE organizations SET rules = '{"methods": ["email_code"]}' WHERE name = 'northwind-dental'`;
  await db`UPDATE person_emails SET verified_at = NULL`;
  await page.goto(hallkeep.recoveryLink());
  await page.getByText("Northwind Dental takes a passkey too").waitFor();
  await at("recover-opens");
  // Someone who has left everywhere.
  await db`UPDATE person_emails SET verified_at = now()`;
  await db`DELETE FROM second_steps`;
  await db`UPDATE memberships SET ended_at = now()`;
  await db`UPDATE organizations SET rules = '{"methods": ["passkey", "password"]}'`;
  hallkeep.run("person", "invite", ROBIN);
  await page.goto(await hallkeep.mailbox.invitation(ROBIN));
  await at("invitation-left");
  await page.getByText("I am new here, or cannot sign in that way any more").click();
  await page.getByText("No app here will know you from before").waitFor();
  await at("invitation-left-new");
}
