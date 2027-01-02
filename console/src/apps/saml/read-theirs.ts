import type { Answer } from "../../api/client.ts";
import type { useApi } from "../../api/organization.ts";
import { atField, ProblemError, toProblem } from "../../lib/problem.ts";
import { withScheme } from "../address.ts";
import { words } from "./TheirSide.words.ts";
import { asAsked } from "./theirs.ts";

export type Theirs = Answer<"post", "/saml/metadata">;

/** A web page, by how it begins: a page to sign in is what stands behind many links. */
const WEB_PAGE = /^(?:<\?xml[^>]*>\s*)?(?:<!--[\s\S]*?-->\s*)*<(?:!doctype\s+html|html)\b/i;

/** What else is pasted for the metadata, and what to say of it. */
const otherThing = (pasted: string): string | undefined => {
  if (WEB_PAGE.test(pasted)) return words.webPage;
  if (/-----BEGIN [A-Z ]*PRIVATE KEY-----/.test(pasted)) return words.privateKey;
  // With its first line, or without.
  if (
    pasted.includes("-----BEGIN CERTIFICATE-----") ||
    /^MII[A-Za-z0-9+/=\s]{100,}$/.test(pasted)
  ) {
    return words.certificate;
  }
  // `[` alone also begins an address of numbers, such as `[::1]`.
  return /^(\{|\[\s*[{["])/.test(pasted) ? words.json : undefined;
};

/** What the API is asked with: the file, or the link with its https://. Nothing else is sent to it. */
export const askedOf = (pasted: string): { text: string } | { address: string } => {
  const typed = pasted.trim();
  if (typed === "") {
    throw new ProblemError({ code: "value_missing", title: words.nothing, detail: "" });
  }
  const other = otherThing(typed);
  if (other !== undefined) {
    throw new ProblemError({ code: "value_wrong", title: other, detail: "", fix: words.whereIs });
  }
  const asked = asAsked(typed);
  return "address" in asked ? { address: withScheme(asked.address) } : asked;
};

/** What an app says of itself in what was pasted: its file, or the link to it. Nothing is saved. */
export const readTheirs = async (
  api: ReturnType<typeof useApi>,
  pasted: string,
): Promise<Theirs> => {
  const asked = askedOf(pasted);
  const said = await api.post("/saml/metadata", {}, asked).catch((thrown) => {
    // What is wrong with what was pasted is said, and not only that something is.
    const problem = toProblem(thrown);
    const wrong = atField(problem, "text") ?? atField(problem, "address") ?? problem;
    // Of a link, a DOCTYPE is that of a web page: metadata has none.
    if ("address" in asked && wrong.title.includes("DOCTYPE")) {
      throw new ProblemError({ ...wrong, title: words.linksWebPage, fix: words.openSignedIn });
    }
    throw new ProblemError(wrong);
  });
  return said.value;
};
