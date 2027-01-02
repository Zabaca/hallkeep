import { asAsked } from "../apps/saml/theirs.ts";
import { ProblemError } from "../lib/problem.ts";
import { words as saml } from "./Saml.words.ts";

const words = saml.pasted;

/*
 * What is pasted for the other server is looked at here, before anything is sent. A server's certificate and its
 * private key often stand in one folder, or in one file, and whoever has the key comes in as anybody who is connected.
 * So nothing goes that is not known to be a certificate, metadata or a link: what it is taken for does not decide it.
 */

/** A private key by its name: in lines of dashes of any kind, as OpenSSH's begins, in the lines over a sealed one, in PuTTY's file, in an address, or in .NET's XML. */
const KEY =
  /PRIVATE(?:[\s_+-]|%20)*KEY|b3BlbnNzaC1rZXktdj|Proc-Type:|DEK-Info:|PuTTY-User-Key|<(?:\w+:)?(?:InverseQ|DP|DQ|D)>|"(?:d|dp|dq|qi)"\s*:/i;

/** DER in base64: a certificate and a private key both begin with M, and no link or name is like it. */
const BARE = /(?:^|[\s:"'>])M[A-Za-z0-9+/_-]{40,}/;

/** Letters without an end, as the middle of a key is, or one under a password. */
const LONG = /(?:^|[\s:"',>])[A-Za-z0-9+/]{40,}={0,2}(?=$|[\s"',<])/;

/** Whatever the lines of dashes call it, a key can be between them. */
const DASHES = /-----(?:BEGIN|END)/;

/**
 * What some servers call themselves. The number that is an elliptic curve's key is 64 such letters too, and nothing
 * tells it from a hash: written so, it gets in. No file that holds a key has it in that form.
 */
const HASH = /^\s*[0-9a-f]{32,128}\s*$/i;

/** The path of a link can be as long, and its slashes are letters of base64 too. */
const withoutLink = (pasted: string) => pasted.replace(/^\s*https?:\/\/[^\s?#]*/i, "");

/** Letters that stand in an address one after another, for as long as no word, dot or dash of an address ends them. */
const RUN = /[A-Za-z0-9+/]{100,}/g;

/**
 * Whether a key stands in an address, such as right behind "https://" or after its path. Anywhere in it a key is told
 * by how it begins. Without its beginning it is a long run, in which something is no word between two slashes.
 */
const isInLink = (pasted: string): boolean => {
  const link = pasted.replace(/%2b/gi, "+").replace(/%2f/gi, "/");
  const starts = link.matchAll(/M(?=([A-Za-z0-9+/]{39}))/g);
  if ([...starts].some(([first, more = ""]) => beginsAsKey(first + more))) return true;
  const [path = ""] = link.split(/[?#]/);
  const isNoWord = (one: string) =>
    one.includes("+") || (one.length >= 32 && /[a-z]/.test(one) && /[A-Z]/.test(one));
  return (path.match(RUN) ?? []).some((run) => run.split("/").some(isNoWord));
};

/** Whether what stands in a field for a link or a name may be a private key, in whole or in part. */
export const mayBeKey = (pasted: string): boolean =>
  KEY.test(pasted) ||
  DASHES.test(pasted) ||
  BARE.test(pasted) ||
  isInLink(pasted) ||
  (!HASH.test(pasted) && LONG.test(withoutLink(pasted)));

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

/** What follows the head of the sequence that begins the DER, and how long the sequence says that is. */
const inside = (der: string): { rest: string; length: number } | undefined => {
  if (der.charCodeAt(0) !== 0x30) return undefined;
  const said = der.charCodeAt(1);
  const more = said < 0x80 ? 0 : said & 0x7f;
  const bytes = [...der.slice(2, 2 + more)].map((one) => one.charCodeAt(0));
  const length = more === 0 ? said : bytes.reduce((sum, one) => sum * 256 + one, 0);
  return { rest: der.slice(2 + more), length };
};

/** What the second thing in the DER begins with, where the first is a sequence too, and else the first. */
const secondIn = (rest: string): number =>
  (rest.charCodeAt(0) === 0x30 ? (inside(rest)?.rest ?? "") : rest).charCodeAt(0);

/**
 * Whether it begins as a certificate does: a sequence, in it another, and in that the version or the serial number.
 * In a private key the first has a number in it, and in one under a password the second begins with a name. It ends
 * where it says, so that no key stands after it.
 */
const isCertificate = (letters: string): boolean => {
  const first = inside(bytesOf(letters) ?? "");
  if (first === undefined || first.rest.length !== first.length) return false;
  return first.rest.charCodeAt(0) === 0x30 && [0xa0, 0x02].includes(secondIn(first.rest));
};

/**
 * Whether letters begin as a private key does, whatever comes after them: with a version in one byte, or under a
 * password with the name of how it is sealed.
 */
const beginsAsKey = (letters: string): boolean => {
  const first = inside(bytesOf(letters.slice(0, 24)) ?? "");
  if (first === undefined) return false;
  const isSealed = first.rest.charCodeAt(0) === 0x30 && secondIn(first.rest) === 0x06;
  return first.rest.startsWith("\x02\x01") || isSealed;
};

const STARTS = /(?<![A-Za-z0-9+/])M[A-Za-z0-9+/]{23,}/g;
const IN_XML = /<(?:[\w.-]+:)?X509Certificate\b[^>]*>([^<]*)</g;

/** As a reader of XML has it: the ends of lines that were written as numbers, and text that is set off. */
const readAs = (xml: string): string =>
  xml
    .replace(/<!\[CDATA\[([\s\S]*?)\]\]>/g, "$1")
    .replace(/&#(?:9|1[03]|32|x0*(?:9|[ad]|20));/gi, " ");

/** Whether a file of metadata has a key in it that no line names: in the place of a certificate, or beside it. */
const hasKey = (written: string): boolean => {
  const xml = readAs(written);
  // A line of a good certificate can begin as a key does: its own public key stands in it. So a certificate is looked
  // at as a whole, and for the beginning of a key only what is beside it.
  const beside = xml.replace(IN_XML, "<>").matchAll(STARTS);
  return (
    !written.endsWith(">") ||
    [...beside].some(([letters]) => beginsAsKey(letters)) ||
    [...xml.matchAll(IN_XML)].some(([, letters = ""]) => !isCertificate(letters))
  );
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
  if ("text" in asked) {
    if (hasKey(asked.text)) throw wrong(words.noneInside, words.noneInsideFix);
    return asked;
  }
  if (!/^https?:\/\/\S+$/i.test(asked.address)) {
    throw wrong(words.noMetadata, words.noMetadataFix);
  }
  if (mayBeKey(asked.address)) throw isKey();
  return asked;
};

/** A name or an address that is typed beside them. */
export const typedIn = (typed: string): string => {
  if (mayBeKey(typed)) throw isKey();
  return typed;
};
