import type { Answer } from "../../api/client.ts";
import type { useApi } from "../../api/organization.ts";
import { atField, ProblemError, toProblem } from "../../lib/problem.ts";
import { withScheme } from "../address.ts";
import { words } from "./TheirSide.words.ts";
import { asAsked } from "./theirs.ts";

export type Theirs = Answer<"post", "/saml/metadata">;

/** A web page, by how it begins: a page to sign in is what stands behind many links. */
const WEB_PAGE = /^(?:<\?xml[^>]*>\s*)?(?:<!--[\s\S]*?-->\s*)*<(?:!doctype\s+html|html)\b/i;

/** A private key, by its first line or by its last: either may be what was left out. */
const KEY = /-----(BEGIN|END) [A-Z ]*PRIVATE KEY-----/;

/** DER in base64 without its lines of dashes: a certificate and a private key both begin with M. */
const BARE = /^M[A-Za-z0-9+/]{40,}={0,2}(?:\s+[A-Za-z0-9+/]+={0,2})*$/;

/** Whether what was pasted may be a private key, which is not left standing in the box. */
export const mayBeKey = (pasted: string): boolean => KEY.test(pasted) || BARE.test(pasted.trim());

/** A link, by how it begins: with its scheme, or with a server whose name has a dot. */
const LINK = /^(?:[a-z][a-z0-9+.-]*:\/\/|\[|localhost(?=[:/]|$)|[^\s/?#]*\.)/i;

/** What else is pasted for the metadata, and what to say of it. */
const otherThing = (pasted: string): string | undefined => {
  if (WEB_PAGE.test(pasted)) return words.webPage;
  if (KEY.test(pasted)) return words.privateKey;
  // Metadata can have one inside, in lines as in a file of its own.
  if (!pasted.startsWith("<") && /-----(BEGIN|END) CERTIFICATE-----/.test(pasted)) {
    return words.certificate;
  }
  if (BARE.test(pasted)) return words.bare;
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
  if (!("address" in asked)) return asked;
  if (!LINK.test(asked.address)) {
    const fix = words.aLink;
    throw new ProblemError({ code: "value_wrong", title: words.noLink, detail: "", fix });
  }
  return { address: withScheme(asked.address) };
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
