import type { components } from "../api/schema.ts";
import type { AuditEntry } from "../log/Sentence.tsx";
import { words } from "./Agent.words.ts";

type Approval = components["schemas"]["Approval"];

/**
 * The log's lines of an agent, with what became of each thing that it asked for beside the asking: the
 * yes or no is an entry of the person's, so it is none of the agent's. Of a request that is answered
 * longer than a week ago the API says nothing, and its line stays as it is.
 */
export const answered = (
  entries: readonly AuditEntry[],
  approvals: readonly Approval[],
  caller: string,
): AuditEntry[] =>
  entries.map((entry) => {
    const asked = entry.kind === "approval_asked" ? entry.details.approval : undefined;
    const of = approvals.find((one) => one.id === asked);
    if (of === undefined) return entry;
    const by = of.answered_by;
    const who =
      by === null ? words.asked.somebody : by.id === caller ? words.asked.you : (by.name ?? "");
    const became = of.done_already ? words.asked.already : words.asked[of.state](who);
    return { ...entry, sentence: `${entry.sentence.replace(/\.$/, "")}. ${became}.` };
  });
