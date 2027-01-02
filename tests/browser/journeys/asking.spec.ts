// An agent's question: an agent is added, asks for something risky, and waits. A person reads what it
// asks and answers, and the log names both of them. Then its key leaks.

import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import type { Locator } from "@playwright/test";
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

/** On how many lines each of these stands in the element, wherever in it they are drawn. */
const linesOf = (element: Locator, parts: string[]) =>
  element.evaluate((root, wanted) => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    while (walker.nextNode()) nodes.push(walker.currentNode as Text);
    const all = nodes.map((node) => node.data).join("");
    /** The node that holds this place of the whole text, and where in it. */
    const at = (place: number): [Text, number] => {
      let before = 0;
      for (const node of nodes) {
        if (place < before + node.data.length) return [node, place - before];
        before += node.data.length;
      }
      throw new Error("beyond the text");
    };
    return wanted.map((part) => {
      const from = all.indexOf(part);
      if (from < 0) return 0;
      const range = document.createRange();
      range.setStart(...at(from));
      const [last, offset] = at(from + part.length - 1);
      range.setEnd(last, offset + 1);
      return new Set([...range.getClientRects()].map((rect) => Math.round(rect.top))).size;
    });
  }, parts);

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
    const pasted = beside(page).locator(".secret-value.first code");
    await expect(pasted).toBeVisible();
    const line = await pasted.innerText();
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
    // The address is read as one thing: broken before its @, or not at all.
    const question = page.getByRole("heading", { level: 1 });
    expect(await linesOf(question, ["ana.duarte", "@example.com"])).toEqual([1, 1]);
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
    await expect(done).toContainText(
      /deploy gave .*Ana Duarte the role admin, allowed by .*Robin Vega \(you\)/,
    );
    await robin.see("the-log");

    // Another request, for a change of the rules: how they are stands beside how they would be, and a
    // no can say why, which the agent reads.
    const rules = await agent(line, "rules change --method passkey");
    expect(rules.code, rules.said).toBe(9);
    const second = /\/approvals\/[^/\s]+\/([0-9a-f-]{36})/.exec(rules.said)?.[1] ?? "";
    await page.goto(home);
    await robin.press(waits.getByRole("link", { name: "Read and answer" }));
    await expect(page.getByRole("columnheader", { name: "Then" })).toBeVisible();
    await expect(page.getByRole("cell", { name: "a passkey and a password" })).toBeVisible();
    await expect(page.getByRole("link", { name: "Sign-in rules in Settings" })).toBeVisible();
    await robin.see("the-rules-now-and-then");
    await robin.press(page.getByText("Say why, if you say no"));
    const why = "Not before the front desk has passkeys.";
    await robin.type(page.getByRole("textbox", { name: /^Every owner, admin, helper and auditor here can read this/ }), why);
    await robin.see("a-no-with-its-reason");
    await robin.press(page.getByRole("button", { name: "No, change nothing" }));
    await expect(page.getByText(`Nothing was changed. In their words: ${why}`)).toBeVisible();
    await robin.see("said-no");
    const heard = await agent(line, `approval show ${second}`);
    expect(heard.said).toMatch(new RegExp(`Why not, in their words +${why}`));
    await robin.press(page.getByRole("link", { name: "Back to the console" }));

    // The key leaks. A new one, and the old one ended, by one press.
    await agents();
    await robin.press(
      page.getByRole("list", { name: "Agents" }).getByRole("button", { name: /deploy/ }),
    );
    await robin.press(beside(page).getByRole("button", { name: "Make a new key" }));
    await robin.tick(beside(page).getByRole("checkbox", { name: /^End the old key at once/ }));
    await robin.see("a-leaked-key");
    await robin.press(
      beside(page).getByRole("button", { name: "Make the key and end the old one" }),
    );
    await expect(beside(page)).toContainText("The old key is ended.");
    const anew = await beside(page).locator(".secret-value.first code").innerText();
    await robin.see("the-new-key");
    await robin.press(beside(page).getByRole("button", { name: "I have saved it" }));
    await expect(title(page)).toHaveText("deploy");
    expect((await agent(line, "whoami")).code).not.toBe(0);
    expect((await agent(anew, "whoami")).said).toContain("deploy");
  });
}
