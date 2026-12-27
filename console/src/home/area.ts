import type { Area } from "../app/area.ts";
import { words } from "./Home.words.ts";

export const area: Area = {
  path: "",
  title: words.title,
  place: "bar",
  order: 0,
  needs: "read",
  screen: () => import("./Home.tsx"),
  told: words.told,
  fixes: words.fixes,
};
