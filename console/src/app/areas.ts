import { addFixes } from "../api/words.ts";
import type { Area, ThingKind } from "./area.ts";

const found = import.meta.glob<Area>(["../*/area.ts", "!../app/area.ts"], {
  eager: true,
  import: "area",
});

/** Every folder that has an `area.ts`. */
export const areas: readonly Area[] = Object.values(found).sort((a, b) => a.order - b.order);

for (const { fixes } of areas) addFixes(fixes ?? {});

/** All that the areas say about one matter, by name. */
export const fromAreas = (what: "told" | "settings"): Record<string, string> =>
  Object.assign({}, ...areas.map((area) => area[what] ?? {}));

const kinds = new Map<string, ThingKind>(
  areas.flatMap((area) => Object.entries(area.things ?? {})),
);

/** What opens for `group.<id>`, or for `new-group`, which has no id yet. */
export const thingOf = (open: string): { kind: ThingKind; id: string } | undefined => {
  const dot = open.indexOf(".");
  const kind = kinds.get(dot === -1 ? open : open.slice(0, dot));
  return kind === undefined ? undefined : { kind, id: dot === -1 ? "" : open.slice(dot + 1) };
};

export const opens = (kind: string): boolean => kinds.has(kind);

export const thingId = (kind: string, id: string): string => `${kind}.${id}`;

export const addressIn = (organization: string, within = ""): string =>
  within === "" ? `/console/${organization}` : `/console/${organization}/${within}`;
