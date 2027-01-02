import { asAsked } from "../apps/saml/theirs.ts";
import { ProblemError } from "../lib/problem.ts";
import { words as saml } from "./Saml.words.ts";

const words = saml.pasted;

/*
 * What is pasted for the other server is looked at here, before anything is sent. A server's certificate and its
 * private key often stand in one folder, or in one file, and whoever has the key comes in as anybody who is connected.
 * So nothing goes that is not known to be a certificate, metadata or a link: what it is taken for does not decide it.
 */

/** A private key by its name: in lines of dashes of any kind, in PuTTY's file, in an address, or in .NET's XML. */
const KEY =
  /PRIVATE(?:[\s_+-]|%20)*KEY|PuTTY-User-Key|<(?:\w+:)?(?:InverseQ|DP|DQ|D)>|"(?:d|dp|dq|qi)"\s*:/i;

/** DER in base64: a certificate and a private key both begin with M, and no link or name is like it. */
const BARE = /(?:^|[\s:"'])M[A-Za-z0-9+/_-]{40,}/;

/** Whether what stands in a field for a link or a name may be a private key, in whole or in part. */
export const mayBeKey = (pasted: string): boolean => KEY.test(pasted) || BARE.test(pasted);

const wrong = (title: string, fix: string) =>
  new ProblemError({ code: "value_wrong", title, detail: "", fix });

const isKey = () => wrong(words.key, words.keyFix);

/** The letters of a DER in base64, or nothing. */
const bytesOf = (letters: string): string | undefined => {
  try {
    return atob(letters.replace(/\s/g, ""));
  } catch {
    return undefined;
  }
};

/** What is inside the sequence that begins the DER. */
const inside = (der: string): string | undefined => {
  if (der.charCodeAt(0) !== 0x30) return undefined;
  const length = der.charCodeAt(1);
  return der.slice(length < 0x80 ? 2 : 2 + (length & 0x7f));
};

/**
 * Whether it begins as a certificate does: a sequence, in it another, and in that the version or the serial number.
 * In a private key the first has a number in it, and in one under a password the second begins with a name.
 */
const isCertificate = (letters: string): boolean => {
  const first = inside(bytesOf(letters) ?? "");
  const second = first === undefined ? undefined : inside(first);
  return second !== undefined && [0xa0, 0x02].includes(second.charCodeAt(0));
};

const BLOCK = /-----BEGIN ((?:X509 |TRUSTED )?CERTIFICATE)-----([\s\S]*?)-----END \1-----/g;

/** The certificate in what was pasted, and nothing else that stood around it. */
export const certificateIn = (pasted: string): string => {
  if (KEY.test(pasted)) throw isKey();
  const blocks = [...pasted.matchAll(BLOCK)];
  const all = blocks.length === 0 ? [pasted] : blocks.map((one) => one[2] ?? "");
  if (!all.every(isCertificate)) throw wrong(words.noCertificate, words.noCertificateFix);
  return blocks.length === 0 ? pasted.trim() : blocks.map((one) => one[0]).join("\n");
};

/** What the API is asked to read: the text of a file, or a link. */
export const metadataIn = (pasted: string): { text: string } | { address: string } => {
  if (KEY.test(pasted)) throw isKey();
  const asked = asAsked(pasted);
  if ("text" in asked) return asked;
  if (!/^https?:\/\/\S+$/i.test(asked.address)) {
    throw wrong(words.noMetadata, words.noMetadataFix);
  }
  return asked;
};

/** A name or an address that is typed beside them. */
export const typedIn = (typed: string): string => {
  if (mayBeKey(typed)) throw isKey();
  return typed;
};
