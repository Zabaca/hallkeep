/** Someone typed or pasted: an address, and the name that came with it when one did. */
export interface Typed {
  address: string;
  name?: string | undefined;
}

const NAMED = /^\s*"?([^"<>]*?)"?\s*<\s*([^<>]+?)\s*>\s*$/;

interface Piece {
  text: string;
  /** Whether a comma parted it from the one before. */
  comma: boolean;
}

/** Cuts one line at commas and semicolons, but not inside quotes or angle brackets. */
const pieces = (line: string): Piece[] => {
  const found: Piece[] = [];
  let piece: Piece = { text: "", comma: false };
  let quoted = false;
  let angled = false;
  for (const letter of line) {
    if (letter === '"') quoted = !quoted;
    else if (letter === "<") angled = true;
    else if (letter === ">") angled = false;
    if (!quoted && !angled && (letter === "," || letter === ";")) {
      found.push(piece);
      piece = { text: "", comma: letter === "," };
    } else piece.text += letter;
  }
  found.push(piece);
  return found;
};

/**
 * "Duarte, Ana <ana@example.com>" without quotes is one person: what stands before the comma is
 * the first half of the name.
 */
const joined = (all: Piece[]): string[] => {
  const whole: string[] = [];
  for (const { text, comma } of all) {
    const before = whole.at(-1)?.trim();
    const named = NAMED.exec(text);
    const half = comma && !text.includes('"') && named !== null && named[1] !== "";
    if (half && before !== undefined && before !== "" && !/[@<"]/.test(before)) {
      whole[whole.length - 1] = `"${before}, ${named[1]}" <${named[2]}>`;
    } else whole.push(text);
  }
  return whole;
};

/** A row of a table, as a spreadsheet gives it: the cells with an address, and the rest a name. */
const row = (line: string): Typed[] => {
  const cells = line
    .split("\t")
    .map((cell) => cell.trim())
    .filter((cell) => cell !== "");
  const addresses = cells.filter((cell) => cell.includes("@"));
  const name = cells
    .filter((cell) => !cell.includes("@"))
    .slice(0, 2)
    .join(" ");
  const [only, ...others] = addresses;
  if (only !== undefined && others.length === 0) {
    return [NAMED.test(only) ? named(only) : { address: only, name: name || undefined }];
  }
  return cells.flatMap(entries);
};

const named = (piece: string): Typed => {
  const found = NAMED.exec(piece);
  return { address: found?.[2] ?? "", name: found?.[1] || undefined };
};

/** Without brackets there can still be several, with only spaces between them. */
const entries = (piece: string): Typed[] =>
  NAMED.test(piece)
    ? [named(piece)]
    : piece
        .trim()
        .split(/\s+/)
        .map((address) => ({ address }));

/**
 * Takes what a mail program or a spreadsheet gives: addresses on lines of their own or after one
 * another, with or without names. Whether an address is one is the server's to say. An address
 * that is there twice counts once.
 */
export const addressesIn = (text: string): Typed[] => {
  const seen = new Set<string>();
  const all: Typed[] = [];
  for (const line of text.split("\n")) {
    const found = line.includes("\t") ? row(line) : joined(pieces(line)).flatMap(entries);
    for (const one of found) {
      const key = one.address.toLowerCase();
      if (key === "" || seen.has(key)) continue;
      seen.add(key);
      all.push(one);
    }
  }
  return all;
};

/** The way it was typed, so that it can stand in the field again. */
export const asTyped = ({ address, name }: Typed): string =>
  name === undefined ? address : `"${name.replaceAll('"', "")}" <${address}>`;
