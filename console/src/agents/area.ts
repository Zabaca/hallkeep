import type { Area } from "../app/area.ts";
import { words } from "./area.words.ts";

/** Its page comes with ticket 24. Until then it only has the words for what happened. */
export const area: Area = {
  path: "agents",
  title: words.title,
  place: "more",
  order: 20,
  needs: "manage_agents",
  told: words.told,
};
