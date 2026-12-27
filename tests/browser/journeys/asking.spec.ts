// An agent's question: an agent is added, asks for something risky, and waits. A person reads what it
// asks and answers, and the log names both of them.

import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { beside, northwind, title } from "../console.ts";
import { expect, test } from "../hallkeep.ts";
import { Person, WAYS } from "./person.ts";

const program = fileURLToPath(new URL("../../../target/debug/hallkeep", import.meta.url));

/** The agent at work, in a shell of its own with the pasted line and nothing else set. */
async function agent(line: string, command: string): Promise<{ code: number; said: string }> {
  try {
    const { stdout } = await promisify(execFile)("sh", ["-c", `${line}\n"${program}" ${command}`], {
      env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "" },
    });
    return { code: 0, said: stdout };
  } catch (thrown) {
    const failed = thrown as { code: number; stdout: string; stderr: string };
    return { code: failed.code, said: failed.stdout + failed.stderr };
  }
}

for (const { width, scheme } of WAYS) {
  test(`an agent asks and a person answers, at ${width} px in ${scheme}`, async ({
    hallkeep,
    page,
  }) => {
    // Robin's passkey is there before the organization is made.
    const robin = await Person.at(page, width, scheme);
    const { home } = await northwind(hallkeep, page);
    /** From any page of the console to the agents. */
    const agents = async () => {
      await robin.press(page.getByRole("button", { name: "More" }));
      await robin.press(page.getByRole("menuitem", { name: "Agents" }));
    };

    await page.goto(home);
    await agents();
    await robin.press(page.getByRole("button", { name: "Add an agent" }).first());
    await robin.type(beside(page).getByRole("textbox", { name: "Name" }), "deploy");
    await robin.tick(beside(page).getByRole("radio", { name: /^Changes things/ }));
    await robin.press(beside(page).getByRole("button", { name: "Add the agent" }));
    await expect(beside(page).locator(".secret-value code").first()).toBeVisible();
    const line = await beside(page).locator(".given code").first().innerText();
    await robin.see("agent-added");
    await robin.press(beside(page).getByRole("button", { name: "I have saved it" }));
    await expect(title(page)).toHaveText("deploy");

    const asked = await agent(line, "person give-role ana.duarte@example.com admin");
    // Its own exit code, so that a program knows that this waits and has not failed.
    expect(asked.code, asked.said).toBe(9);
    const id = /\/approvals\/[^/\s]+\/([0-9a-f-]{36})/.exec(asked.said)?.[1] ?? "";
    expect(id, asked.said).not.toBe("");

    // Robin comes to it later than the sign-in counts for.
    await hallkeep.database`UPDATE session_proofs SET proven_at = now() - interval '16 minutes'`;
    await page.goto(home);
    await expect(title(page)).toHaveText("One request waits");
    const waits = page.getByRole("list", { name: "What waits for an answer" });
    await expect(waits).toContainText("The agent “deploy” asks:");
    await expect(waits).toContainText('Make "Ana Duarte" ("ana.duarte@example.com") an admin');
    await robin.see("one-waits");
    await robin.press(waits.getByRole("link", { name: "Read and answer" }));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(
      'The agent "deploy" asks to make "Ana Duarte" ("ana.duarte@example.com") an admin',
    );
    await expect(page.getByText("that Robin Vega answers for")).toBeVisible();
    await robin.see("its-question");

    // A yes takes a sign-in from the last minutes, and leads back to the question.
    await robin.press(page.getByRole("link", { name: "Sign in again" }));
    await robin.press(page.getByRole("button", { name: "Use your passkey" }));
    await robin.press(page.getByRole("button", { name: /^Yes, / }));
    await expect(page.getByText("Robin Vega said yes just now. It is done.")).toBeVisible();
    await robin.see("answered");
    const told = await agent(line, `approval show ${id}`);
    expect(told.said).toContain("Robin Vega");

    // The log, from the agent's own page: who did it, and who allowed it.
    await robin.press(page.getByRole("link", { name: "Back to the console" }));
    await agents();
    await robin.press(
      page.getByRole("list", { name: "Agents" }).getByRole("button", { name: /deploy/ }),
    );
    await robin.press(beside(page).getByRole("link", { name: "All that it did" }));
    const done = page.getByRole("listitem").filter({ hasText: "the role admin" });
    await expect(done).toContainText(/deploy gave .*Ana Duarte the role admin, allowed by you/);
    await robin.see("the-log");
  });
}
