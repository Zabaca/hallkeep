import type { Area } from "../app/area.ts";
import { words } from "./Person.words.ts";

/** Its page comes with ticket 23. A person opens beside whatever names them. */
export const area: Area = {
  path: "people",
  title: words.people,
  place: "bar",
  order: 20,
  needs: "read",
  things: {
    person: { title: words.kind, needs: "read", part: () => import("./Person.tsx") },
  },
};
