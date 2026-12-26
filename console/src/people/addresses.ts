/** Someone typed or pasted: an address, and the name that came with it when one did. */
export interface Typed {
  address: string;
  name?: string | undefined;
}

/** How many can be sent at once. */
export const MOST_AT_ONCE = 100;

const NAMED = /^\s*"?([^"<>]*?)"?\s*<\s*([^<>]+?)\s*>\s*$/;

/** Cuts at commas, semicolons and new lines, but not inside quotes or angle brackets. */
const pieces = (text: string): string[] => {
  const found: string[] = [];
  let piece = "";
  let quoted = false;
  let angled = false;
  for (const letter of text) {
    if (letter === '"') quoted = !quoted;
    else if (letter === "<") angled = true;
    else if (letter === ">") angled = false;
    const cuts = letter === "\n" || (!quoted && !angled && (letter === "," || letter === ";"));
    if (cuts) {
      found.push(piece);
      piece = "";
      quoted = false;
      angled = false;
    } else piece += letter;
  }
  found.push(piece);
  return found;
};

/**
 * Takes what a mail program or a spreadsheet gives: addresses on lines of their own or after one
 * another, with or without names. Whether an address is one is the server's to say. An address
 * that is there twice counts once.
 */
export const addressesIn = (text: string): Typed[] => {
  const seen = new Set<string>();
  const all: Typed[] = [];
  for (const piece of pieces(text)) {
    const named = NAMED.exec(piece);
    // Without brackets there can still be several, with only spaces between them.
    const each: Typed[] =
      named === null
        ? piece
            .trim()
            .split(/\s+/)
            .map((address) => ({ address }))
        : [{ address: named[2] ?? "", name: named[1] || undefined }];
    for (const one of each) {
      const key = one.address.toLowerCase();
      if (key === "" || seen.has(key)) continue;
      seen.add(key);
      all.push(one);
    }
  }
  return all;
};
