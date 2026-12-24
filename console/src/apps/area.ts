import type { Area } from "../app/area.ts";
import { words } from "./App.words.ts";

/** Its page comes with ticket 22. An app opens beside whatever names it. */
export const area: Area = {
  path: "apps",
  title: words.apps,
  place: "bar",
  order: 10,
  needs: "read",
  things: { app: { title: words.kind, needs: "read", part: () => import("./App.tsx") } },
};
