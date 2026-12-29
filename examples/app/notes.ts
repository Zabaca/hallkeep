// What Notes keeps. Every function takes the organization first, and nothing here looks in all of them:
// so a page of one customer has no way to another's notes, whatever else is wrong with it.
//
// In the memory of one process, for an example. In a database it is a column `organization_id` in every
// table, in every WHERE, and in front in every index.

export interface Note {
  id: string;
  text: string;
  /** Who wrote it. Their id is the same at every customer, so it is never what a note is found by. */
  by: { sub: string; name: string };
  at: Date;
}

const LONGEST = 1000;
const kept = new Map<string, Note[]>();

export function list(organization: string): readonly Note[] {
  return kept.get(organization) ?? [];
}

/** Says what is wrong with the text, or keeps it. */
export function add(organization: string, by: Note["by"], text: string): string | undefined {
  const said = text.trim();
  if (said === "") return "Write something first.";
  if (said.length > LONGEST) return `A note has ${LONGEST} letters at most, and this one has ${said.length}.`;
  kept.set(organization, [{ id: crypto.randomUUID(), text: said, by, at: new Date() }, ...list(organization)]);
  return undefined;
}

/** False when this organization has no such note, also when another one has. */
export function remove(organization: string, id: string): boolean {
  const left = list(organization).filter((note) => note.id !== id);
  if (left.length === list(organization).length) return false;
  kept.set(organization, left);
  return true;
}
