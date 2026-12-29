import type { Answer } from "../../api/client.ts";
import type { useApi } from "../../api/organization.ts";
import { atField, ProblemError, toProblem } from "../../lib/problem.ts";
import { words } from "./TheirSide.words.ts";
import { asAsked } from "./theirs.ts";

export type Theirs = Answer<"post", "/saml/metadata">;

/** What an app says of itself in what was pasted: its file, or the link to it. Nothing is saved. */
export const readTheirs = async (
  api: ReturnType<typeof useApi>,
  pasted: string,
): Promise<Theirs> => {
  if (pasted.trim() === "") {
    throw new ProblemError({ code: "value_missing", title: words.nothing, detail: "" });
  }
  const said = await api.post("/saml/metadata", {}, asAsked(pasted)).catch((thrown) => {
    // What is wrong with what was pasted is said, and not only that something is.
    const problem = toProblem(thrown);
    throw new ProblemError(atField(problem, "text") ?? atField(problem, "address") ?? problem);
  });
  return said.value;
};
