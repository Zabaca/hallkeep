import type { Area } from "../app/area.ts";
import { words } from "./area.words.ts";

/** The third place of a customer of an app: its name, what was done in it, and ending it. */
export const area: Area = {
  path: "organization",
  title: words.title,
  place: "none",
  order: 40,
  customer: { order: 30 },
  needs: "read",
  screen: () => import("./Organization.tsx"),
};
