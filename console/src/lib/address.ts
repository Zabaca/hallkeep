export type AddressPart = "scheme" | "user" | "host" | "port" | "path" | "query" | "fragment";

export const addressParts: readonly AddressPart[] = [
  "scheme",
  "user",
  "host",
  "port",
  "path",
  "query",
  "fragment",
];

export type Split = Record<AddressPart, string>;

/**
 * An address cut into its parts without changing a character of it. URL() is not used: it
 * lowercases the host, drops a default port and re-encodes, and a redirect address has to
 * match exactly, so those are differences an admin needs to see.
 */
export const splitAddress = (address: string): Split => {
  const [, scheme = "", authority = "", path = "", query = "", fragment = ""] =
    /^([a-zA-Z][a-zA-Z0-9+.-]*:(?:\/\/)?)?((?<=\/\/)[^/\\?#]*)?([^?#]*)(\?[^#]*)?(#[\s\S]*)?$/.exec(
      address,
    ) ?? [undefined, "", "", address];
  // Everything up to the last @ is a user name, however much it looks like a host.
  const at = authority.lastIndexOf("@") + 1;
  const [, host = "", port = ""] =
    /^(\[[^\]]*\]|[\s\S]*?)(:[0-9]*)?$/.exec(authority.slice(at)) ?? [];
  return { scheme, user: authority.slice(0, at), host, port, path, query, fragment };
};

export interface Compared {
  part: AddressPart;
  differs: boolean;
  /** Each side as what both share at its start, what differs, and what both share at its end. */
  sent: [string, string, string];
  allowed: [string, string, string];
}

/** Marks only what differs inside a long part; a short one is marked whole. */
const cut = (first: string, second: string) => {
  // By code point, so that no character is cut in half.
  const a = [...first];
  const b = [...second];
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start += 1;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a.at(-1 - end) === b.at(-1 - end)) {
    end += 1;
  }
  const of = (s: string[]): [string, string, string] => [
    s.slice(0, start).join(""),
    s.slice(start, s.length - end).join(""),
    s.slice(s.length - end).join(""),
  ];
  return [of(a), of(b)] as const;
};

/**
 * An address as it can be read. A space, a control or direction mark, or a letter from another
 * alphabet is spelled out: an address holds none of them, and unseen or mistaken for another
 * it would make two different addresses look the same.
 */
export const legible = (text: string): string =>
  text.replace(
    /[^!-~]/gu,
    (c) => `<U+${(c.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}>`,
  );

/** The parts of two addresses, side by side. A part neither one has is left out. */
export const compareAddresses = (sent: string, allowed: string): Compared[] => {
  const a = splitAddress(sent);
  const b = splitAddress(allowed);
  return addressParts
    .filter((part) => a[part] !== "" || b[part] !== "")
    .map((part) => {
      const differs = a[part] !== b[part];
      if (differs && (part === "path" || part === "query")) {
        const [left, right] = cut(a[part], b[part]);
        return { part, differs, sent: left, allowed: right };
      }
      const whole = (s: string): [string, string, string] => (differs ? ["", s, ""] : [s, "", ""]);
      return { part, differs, sent: whole(a[part]), allowed: whole(b[part]) };
    });
};
